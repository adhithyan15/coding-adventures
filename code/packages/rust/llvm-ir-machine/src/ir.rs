//! The loaded form of a module: what the checker checks and the interpreter
//! runs. Names are gone; values, blocks, functions and globals are indices.

use crate::types::{TyId, Types};

#[derive(Debug, Default)]
pub struct Module {
    pub types: Types,
    pub globals: Vec<Global>,
    pub functions: Vec<Function>,
    pub externs: Vec<Extern>,
}

/// A module global: its initial bytes and whether it may be stored to.
#[derive(Debug)]
pub struct Global {
    pub size: u64,
    /// The type's alignment, or the larger one written.
    pub align: u64,
    /// Empty means all zero, `size` long. Nothing is materialised until the
    /// run charges it to the memory budget.
    pub init: Vec<u8>,
    pub constant: bool,
}

/// A `declare`d function, matched against the shim table at load.
#[derive(Debug)]
pub struct Extern {
    pub name: String,
    pub ret: TyId,
    pub params: Vec<TyId>,
    pub variadic: bool,
    pub noreturn: bool,
    /// Index into [`crate::shims::SHIMS`].
    pub shim: usize,
}

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub line: u32,
    pub ret: TyId,
    pub noreturn: bool,
    /// The first `params` values are the parameters.
    pub params: usize,
    /// The type of every SSA value.
    pub values: Vec<TyId>,
    pub value_names: Vec<String>,
    /// Block 0 is the entry.
    pub blocks: Vec<Block>,
}

#[derive(Debug, Default)]
pub struct Block {
    pub label: String,
    pub insts: Vec<Inst>,
}

#[derive(Debug)]
pub struct Inst {
    pub dst: Option<u32>,
    pub op: Op,
    pub line: u32,
}

/// An operand. A constant's type comes from where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    Local(u32),
    Int(i128),
    Double(u64),
    Null,
    /// The address of a global.
    Global(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callee {
    Function(u32),
    Extern(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    UDiv,
    SDiv,
    URem,
    SRem,
    Shl,
    LShr,
    AShr,
    And,
    Or,
    Xor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ICmp {
    Eq,
    Ne,
    Slt,
    Sle,
    Sgt,
    Sge,
    Ult,
    Ule,
    Ugt,
    Uge,
}

/// The six ordered predicates the back end writes. `one` is "ordered and not
/// equal": false when either side is NaN (LangRef), whatever the IIR meant
/// (#23613).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FCmp {
    Oeq,
    One,
    Olt,
    Ole,
    Ogt,
    Oge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastOp {
    Trunc,
    Zext,
    Sext,
    Bitcast,
    PtrToInt,
    IntToPtr,
    SiToFp,
    FpToSi,
}

#[derive(Debug)]
pub enum Op {
    Bin { op: BinOp, ty: TyId, a: Operand, b: Operand },
    FBin { op: FBinOp, a: Operand, b: Operand },
    FNeg { a: Operand },
    ICmp { pred: ICmp, ty: TyId, a: Operand, b: Operand },
    FCmp { pred: FCmp, a: Operand, b: Operand },
    Cast { op: CastOp, from: TyId, to: TyId, a: Operand },
    Alloca { ty: TyId },
    Load { ty: TyId, ptr: Operand },
    Store { ty: TyId, value: Operand, ptr: Operand },
    Gep { inbounds: bool, elem: TyId, ptr: Operand, index_ty: TyId, index: Operand },
    Select { cond: Operand, ty: TyId, a: Operand, b: Operand },
    /// Incoming values paired with predecessor block indices.
    Phi { ty: TyId, incoming: Vec<(Operand, u32)> },
    ExtractValue { agg_ty: TyId, agg: Operand, index: u32 },
    Call { callee: Callee, args: Vec<(TyId, Operand)> },
    Br { target: u32 },
    CondBr { cond: Operand, then: u32, otherwise: u32 },
    Ret { value: Option<(TyId, Operand)> },
    Unreachable,
}

impl Op {
    pub fn is_terminator(&self) -> bool {
        matches!(self, Op::Br { .. } | Op::CondBr { .. } | Op::Ret { .. } | Op::Unreachable)
    }

    /// The blocks control may go to next.
    pub fn successors(&self) -> [Option<u32>; 2] {
        match *self {
            Op::Br { target } => [Some(target), None],
            Op::CondBr { then, otherwise, .. } => [Some(then), Some(otherwise)],
            _ => [None, None],
        }
    }
}
