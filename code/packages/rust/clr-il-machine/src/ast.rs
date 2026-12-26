//! What a `.il` file says, after names are resolved.

use crate::shims::Shim;

/// A CIL type the back end writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ty {
    Void,
    Bool,
    Char,
    UInt8,
    Int32,
    Int64,
    Float32,
    Float64,
    String,
    Object,
    Array(Box<Ty>),
    ByRef(Box<Ty>),
    /// A library class the shims know.
    Class(Class),
}

/// The library classes that appear as types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    TextWriter,
    TextReader,
    Stream,
    CultureInfo,
    FormatProvider,
    Encoding,
    Exception,
}

impl Ty {
    /// Whether values of the type are object references.
    pub(crate) fn is_reference(&self) -> bool {
        matches!(self, Ty::String | Ty::Object | Ty::Array(_) | Ty::Class(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    AddOvf,
    SubOvf,
    MulOvf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShiftOp {
    Shl,
    Shr,
    ShrUn,
}

/// The comparisons, used both by `ceq`-family and by compare-and-branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cmp {
    Eq,
    Gt,
    GtUn,
    Lt,
    LtUn,
    Ge,
    LeUn,
    NeUn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Conv {
    I4,
    I8,
    U1,
    U2,
    R8,
    OvfI4,
    OvfI8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Elem {
    Ref,
    I1,
    U1,
    I4,
    I8,
    R4,
    R8,
}

/// Where a call goes: a method in this module, or a library shim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Callee {
    Method(usize),
    Shim(Shim),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Op {
    LdArg(usize),
    StArg(usize),
    LdLoc(usize),
    StLoc(usize),
    LdLocA(usize),
    LdcI4(i32),
    LdcI8(i64),
    LdcR4(f32),
    LdcR8(f64),
    LdStr(Vec<u16>),
    LdNull,
    Bin(BinOp),
    Shift(ShiftOp),
    Neg,
    Not,
    Compare(Cmp),
    Br(usize),
    BrTrue(usize),
    BrFalse(usize),
    BrCmp(Cmp, usize),
    Conv(Conv),
    Pop,
    Ret,
    Throw,
    Call(Callee),
    NewException,
    Box(Ty),
    UnboxAny(Ty),
    CastClass(Ty),
    IsInst(Ty),
    NewArr(Ty),
    LdLen,
    LdElem(Elem),
    StElem(Elem),
    StIndI4,
    LdSFld(usize),
    StSFld(usize),
}

#[derive(Debug)]
pub(crate) struct Instr {
    pub(crate) op: Op,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) struct Method {
    pub(crate) name: String,
    pub(crate) ret: Ty,
    pub(crate) params: Vec<Ty>,
    pub(crate) locals: Vec<Ty>,
    pub(crate) maxstack: usize,
    pub(crate) code: Vec<Instr>,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) struct Module {
    pub(crate) fields: Vec<Ty>,
    pub(crate) methods: Vec<Method>,
    pub(crate) entry: usize,
}
