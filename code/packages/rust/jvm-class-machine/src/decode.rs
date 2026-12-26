//! Code bytes to instructions, with every operand resolved (JVMS §4.9.1, §6.5).
//!
//! This is the machine's own opcode table (LANG110 SM20). It covers the forms
//! `iir-to-jvm-class-file` can emit, listed in [`FORMS`]; anything else that the
//! JVM defines is `Unmodelled`, and anything it does not define is rejected.
//!
//! All instructions are decoded and resolved here, reached or not (SM07).
//!
//! An [`Insn`] has a fixed size: every name, string and descriptor in it is a
//! shared pointer (see [`crate::intern`]), never a copy of constant-pool text.

use crate::classfile::{self, ClassFile, Const};
use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::intern::{key, Names, Sig};
use crate::limits::Budget;
use crate::shims::{self, Access, Shim};
use crate::types::{self, Type};
use std::collections::HashMap;
use std::rc::Rc;

/// The committed table of modelled instruction forms (SM12): opcode and name.
pub const FORMS: &[(u8, &str)] = &[
    (0x01, "aconst_null"), (0x02, "iconst_m1"), (0x03, "iconst_0"), (0x04, "iconst_1"), (0x05, "iconst_2"),
    (0x06, "iconst_3"), (0x07, "iconst_4"), (0x08, "iconst_5"), (0x09, "lconst_0"), (0x0a, "lconst_1"),
    (0x0b, "fconst_0"), (0x0c, "fconst_1"), (0x0d, "fconst_2"), (0x0e, "dconst_0"), (0x0f, "dconst_1"),
    (0x10, "bipush"), (0x11, "sipush"), (0x12, "ldc"), (0x13, "ldc_w"), (0x14, "ldc2_w"),
    (0x15, "iload"), (0x16, "lload"), (0x17, "fload"), (0x18, "dload"), (0x19, "aload"),
    (0x1a, "iload_0"), (0x1b, "iload_1"), (0x1c, "iload_2"), (0x1d, "iload_3"),
    (0x2e, "iaload"), (0x2f, "laload"), (0x30, "faload"), (0x31, "daload"), (0x32, "aaload"), (0x33, "baload"),
    (0x36, "istore"), (0x37, "lstore"), (0x38, "fstore"), (0x39, "dstore"), (0x3a, "astore"),
    (0x3b, "istore_0"), (0x3c, "istore_1"), (0x3d, "istore_2"), (0x3e, "istore_3"),
    (0x4f, "iastore"), (0x50, "lastore"), (0x51, "fastore"), (0x52, "dastore"), (0x53, "aastore"), (0x54, "bastore"),
    (0x59, "dup"), (0x5c, "dup2"), (0x5f, "swap"),
    (0x60, "iadd"), (0x61, "ladd"), (0x62, "fadd"), (0x63, "dadd"), (0x64, "isub"), (0x65, "lsub"),
    (0x66, "fsub"), (0x67, "dsub"), (0x68, "imul"), (0x69, "lmul"), (0x6a, "fmul"), (0x6b, "dmul"),
    (0x6c, "idiv"), (0x6d, "ldiv"), (0x6e, "fdiv"), (0x6f, "ddiv"), (0x70, "irem"), (0x71, "lrem"),
    (0x74, "ineg"), (0x75, "lneg"), (0x76, "fneg"), (0x77, "dneg"),
    (0x78, "ishl"), (0x79, "lshl"), (0x7a, "ishr"), (0x7b, "lshr"), (0x7d, "lushr"),
    (0x7e, "iand"), (0x7f, "land"), (0x80, "ior"), (0x81, "lor"), (0x82, "ixor"), (0x83, "lxor"),
    (0x85, "i2l"), (0x87, "i2d"), (0x88, "l2i"), (0x8a, "l2d"), (0x8e, "d2i"), (0x8f, "d2l"),
    (0x94, "lcmp"), (0x97, "dcmpl"), (0x98, "dcmpg"),
    (0x99, "ifeq"), (0x9a, "ifne"), (0x9b, "iflt"), (0x9c, "ifge"), (0x9d, "ifgt"), (0x9e, "ifle"),
    (0x9f, "if_icmpeq"), (0xa0, "if_icmpne"), (0xa1, "if_icmplt"), (0xa2, "if_icmpge"), (0xa3, "if_icmpgt"), (0xa4, "if_icmple"),
    (0xa7, "goto"), (0xac, "ireturn"), (0xad, "lreturn"), (0xae, "freturn"), (0xaf, "dreturn"), (0xb0, "areturn"), (0xb1, "return"),
    (0xb2, "getstatic"), (0xb3, "putstatic"), (0xb6, "invokevirtual"), (0xb7, "invokespecial"), (0xb8, "invokestatic"),
    (0xbb, "new"), (0xbc, "newarray"), (0xbd, "anewarray"), (0xbe, "arraylength"), (0xbf, "athrow"),
    (0xc0, "checkcast"), (0xc1, "instanceof"), (0xc4, "wide"), (0xc6, "ifnull"),
];

/// The computational type of a value in a local or on the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Int,
    Float,
    Long,
    Double,
    Ref,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Elem {
    Byte,
    Int,
    Float,
    Long,
    Double,
    Ref,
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
    Shl,
    Shr,
    Ushr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cond {
    Eq,
    Ne,
    Lt,
    Ge,
    Gt,
    Le,
}

#[derive(Debug)]
pub(crate) enum Callee {
    Method(usize),
    Shim(Shim),
}

#[derive(Debug)]
pub(crate) struct Invoke {
    pub callee: Callee,
    pub owner: Rc<str>,
    pub name: Rc<str>,
    pub sig: Rc<Sig>,
}

#[derive(Debug)]
pub(crate) enum FieldTarget {
    Module(usize),
    Shim(Shim),
}

/// One decoded instruction. Branch operands are instruction indices.
#[derive(Debug)]
pub(crate) enum Insn {
    Null,
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Str(Rc<[u16]>),
    Load(Kind, usize),
    Store(Kind, usize),
    ALoad(Elem),
    AStore(Elem),
    Dup,
    Dup2,
    Swap,
    Bin(Kind, BinOp),
    Neg(Kind),
    Convert(Kind, Kind),
    Lcmp,
    /// The result when either operand is NaN: -1 (`dcmpl`) or 1 (`dcmpg`).
    Dcmp(i32),
    If(Cond, usize),
    IfIcmp(Cond, usize),
    IfNull(usize),
    Goto(usize),
    Return(Option<Kind>),
    GetStatic(FieldTarget, Type),
    PutStatic(FieldTarget, Type),
    InvokeStatic(Invoke),
    InvokeVirtual(Invoke),
    InvokeSpecial(Invoke),
    New(Rc<str>),
    /// The array class made, e.g. `[J`, and its element class if it holds
    /// references.
    NewArray(Rc<str>, Option<Rc<str>>),
    ArrayLength,
    Athrow,
    CheckCast(Rc<str>),
    InstanceOf(Rc<str>),
}

#[derive(Debug)]
pub(crate) struct Catch {
    /// Instruction indices: protected range `[start, end)` and handler.
    pub start: usize,
    pub end: usize,
    pub target: usize,
    pub class: Rc<str>,
    /// `false` for a catch-all, which catches anything.
    pub typed: bool,
}

#[derive(Debug)]
pub(crate) struct Method {
    pub name: Rc<str>,
    pub descriptor: Rc<str>,
    pub sig: Rc<Sig>,
    pub max_stack: usize,
    pub max_locals: usize,
    pub code: Vec<Insn>,
    /// The byte offset of each instruction, for messages.
    pub offsets: Vec<usize>,
    pub catches: Vec<Catch>,
}

#[derive(Debug)]
pub(crate) struct Class {
    pub name: Rc<str>,
    pub fields: Vec<(Rc<str>, Type)>,
    pub methods: Vec<Method>,
}

/// `(name, descriptor)` identities to an index into [`Class`].
type Members = HashMap<(usize, usize), usize>;

struct Ctx<'a> {
    file: &'a ClassFile,
    this_name: &'a str,
    fields: &'a Members,
    methods: &'a Members,
    names: &'a mut Names,
    method: &'a str,
}

impl<'a> Ctx<'a> {
    fn constant(&self, index: u16, at: usize) -> Result<&'a Const, LoadError> {
        let file: &'a ClassFile = self.file;
        file.pool.get(usize::from(index)).map_or_else(
            || reject(LoadCode::ConstantPool, self.method, at, format!("constant #{index} is out of range")),
            Ok,
        )
    }

    /// `ldc` and `ldc_w`: one-word constants.
    fn narrow_constant(&self, index: u16, at: usize) -> Result<Insn, LoadError> {
        match self.constant(index, at)? {
            Const::Integer(v) => Ok(Insn::Int(*v)),
            Const::String(s) => Ok(Insn::Str(self.file.utf8(*s)?.clone())),
            Const::Class(_) => unmodelled("ldc of a class", self.method, at),
            _ => reject(LoadCode::ConstantPool, self.method, at, "ldc needs a one-word constant"),
        }
    }

    fn class_operand(&self, index: u16, at: usize) -> Result<Rc<str>, LoadError> {
        match self.constant(index, at)? {
            Const::Class(_) => self.file.class_name(index),
            _ => reject(LoadCode::ConstantPool, self.method, at, "expected a Class entry"),
        }
    }

    fn field(&mut self, index: u16, at: usize) -> Result<(FieldTarget, Type), LoadError> {
        let Const::Fieldref(class, nt) = *self.constant(index, at)? else {
            return reject(LoadCode::ConstantPool, self.method, at, "expected a Fieldref");
        };
        let (owner, name, descriptor) = self.file.member(class, nt)?;
        let Some(ty) = self.names.field(&descriptor) else {
            return reject(LoadCode::Descriptor, self.method, at, format!("bad field descriptor {descriptor}"));
        };
        if *owner == *self.this_name {
            return match self.fields.get(&(key(&name), key(&descriptor))) {
                Some(&i) => Ok((FieldTarget::Module(i), ty)),
                None => reject(LoadCode::Unresolved, self.method, at, format!("no field {name}:{descriptor}")),
            };
        }
        match shims::lookup(Access::Field, &owner, &name, &descriptor) {
            Some(shim) => Ok((FieldTarget::Shim(shim), ty)),
            None => unmodelled(format!("field {owner}.{name}:{descriptor}"), self.method, at),
        }
    }

    fn invoke(&mut self, access: Access, index: u16, at: usize) -> Result<Invoke, LoadError> {
        let Const::Methodref(class, nt) = *self.constant(index, at)? else {
            return reject(LoadCode::ConstantPool, self.method, at, "expected a Methodref");
        };
        let (owner, name, descriptor) = self.file.member(class, nt)?;
        let Some(sig) = self.names.method(&descriptor) else {
            return reject(LoadCode::Descriptor, self.method, at, format!("bad method descriptor {descriptor}"));
        };
        // §4.9.1: only invokespecial may name `<init>`, and nothing names `<clinit>`.
        if name.starts_with('<') && !(access == Access::Special && &*name == "<init>" && sig.ret.is_none()) {
            return reject(LoadCode::Instruction, self.method, at, format!("cannot invoke {name} this way"));
        }
        let callee = if *owner == *self.this_name {
            if access != Access::Static {
                return unmodelled("instance call on the module class", self.method, at);
            }
            match self.methods.get(&(key(&name), key(&descriptor))) {
                Some(&i) => Callee::Method(i),
                None => return reject(LoadCode::Unresolved, self.method, at, format!("no method {name}{descriptor}")),
            }
        } else {
            match shims::lookup(access, &owner, &name, &descriptor) {
                Some(shim) => Callee::Shim(shim),
                None => return unmodelled(format!("method {owner}.{name}{descriptor}"), self.method, at),
            }
        };
        Ok(Invoke { callee, owner, name, sig })
    }
}

fn array_type(atype: u8) -> Option<&'static str> {
    // Table 6.5.newarray-A. boolean, char and short have no modelled access.
    match atype {
        6 => Some("[F"),
        7 => Some("[D"),
        8 => Some("[B"),
        10 => Some("[I"),
        11 => Some("[J"),
        _ => None,
    }
}

/// An instruction before branch offsets become indices.
enum Raw {
    Done(Insn),
    Branch(fn(Cond, usize) -> Insn, Cond, i16),
}

const CONDS: [Cond; 6] = [Cond::Eq, Cond::Ne, Cond::Lt, Cond::Ge, Cond::Gt, Cond::Le];
const KINDS: [Kind; 5] = [Kind::Int, Kind::Long, Kind::Float, Kind::Double, Kind::Ref];

/// Decode the instruction at `at`, returning it and its length.
fn one(ctx: &mut Ctx<'_>, code: &[u8], at: usize) -> Result<(Raw, usize), LoadError> {
    use Insn as I;
    let method = ctx.method;
    let short = || LoadError::Rejected {
        code: LoadCode::Instruction,
        method: method.to_string(),
        offset: at,
        detail: "truncated instruction".to_string(),
    };
    let u1 = |k: usize| code.get(at + k).copied().ok_or_else(short);
    let u2 = |k: usize| Ok::<u16, LoadError>(u16::from_be_bytes([u1(k)?, u1(k + 1)?]));
    let op = u1(0)?;
    let done = |insn: Insn, length: usize| Ok((Raw::Done(insn), length));
    let cond = |k: u8| CONDS[usize::from(k) % 6];
    let kind = |k: u8| KINDS[usize::from(k) % 5];
    let num = |k: u8| [Kind::Int, Kind::Long, Kind::Float, Kind::Double][usize::from(k) % 4];
    let jump = |make: fn(Cond, usize) -> Insn, c: Cond| Ok((Raw::Branch(make, c, u2(1)? as i16), 3));
    match op {
        0x01 => done(I::Null, 1),
        0x02..=0x08 => done(I::Int(i32::from(op) - 3), 1),
        0x09 | 0x0a => done(I::Long(i64::from(op - 0x09)), 1),
        0x0b..=0x0d => done(I::Float(f32::from(op - 0x0b)), 1),
        0x0e | 0x0f => done(I::Double(f64::from(op - 0x0e)), 1),
        0x10 => done(I::Int(i32::from(u1(1)? as i8)), 2),
        0x11 => done(I::Int(i32::from(u2(1)? as i16)), 3),
        0x12 => done(ctx.narrow_constant(u16::from(u1(1)?), at)?, 2),
        0x13 => done(ctx.narrow_constant(u2(1)?, at)?, 3),
        0x14 => match ctx.constant(u2(1)?, at)? {
            Const::Long(v) => done(I::Long(*v), 3),
            Const::Double(bits) => done(I::Double(f64::from_bits(*bits)), 3),
            _ => reject(LoadCode::ConstantPool, ctx.method, at, "ldc2_w needs a long or double"),
        },
        0x15..=0x19 => done(I::Load(kind(op - 0x15), usize::from(u1(1)?)), 2),
        0x1a..=0x1d => done(I::Load(Kind::Int, usize::from(op - 0x1a)), 1),
        0x2e => done(I::ALoad(Elem::Int), 1),
        0x2f => done(I::ALoad(Elem::Long), 1),
        0x30 => done(I::ALoad(Elem::Float), 1),
        0x31 => done(I::ALoad(Elem::Double), 1),
        0x32 => done(I::ALoad(Elem::Ref), 1),
        0x33 => done(I::ALoad(Elem::Byte), 1),
        0x36..=0x3a => done(I::Store(kind(op - 0x36), usize::from(u1(1)?)), 2),
        0x3b..=0x3e => done(I::Store(Kind::Int, usize::from(op - 0x3b)), 1),
        0x4f => done(I::AStore(Elem::Int), 1),
        0x50 => done(I::AStore(Elem::Long), 1),
        0x51 => done(I::AStore(Elem::Float), 1),
        0x52 => done(I::AStore(Elem::Double), 1),
        0x53 => done(I::AStore(Elem::Ref), 1),
        0x54 => done(I::AStore(Elem::Byte), 1),
        0x59 => done(I::Dup, 1),
        0x5c => done(I::Dup2, 1),
        0x5f => done(I::Swap, 1),
        // 0x60..=0x73 come in (int, long, float, double) groups.
        // `frem` and `drem` (0x72, 0x73) are never emitted.
        0x60..=0x71 => {
            let operation = [BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Div, BinOp::Rem][usize::from((op - 0x60) / 4)];
            done(I::Bin(num(op - 0x60), operation), 1)
        }
        0x74..=0x77 => done(I::Neg(num(op - 0x74)), 1),
        0x78 => done(I::Bin(Kind::Int, BinOp::Shl), 1),
        0x79 => done(I::Bin(Kind::Long, BinOp::Shl), 1),
        0x7a => done(I::Bin(Kind::Int, BinOp::Shr), 1),
        0x7b => done(I::Bin(Kind::Long, BinOp::Shr), 1),
        0x7d => done(I::Bin(Kind::Long, BinOp::Ushr), 1),
        0x7e => done(I::Bin(Kind::Int, BinOp::And), 1),
        0x7f => done(I::Bin(Kind::Long, BinOp::And), 1),
        0x80 => done(I::Bin(Kind::Int, BinOp::Or), 1),
        0x81 => done(I::Bin(Kind::Long, BinOp::Or), 1),
        0x82 => done(I::Bin(Kind::Int, BinOp::Xor), 1),
        0x83 => done(I::Bin(Kind::Long, BinOp::Xor), 1),
        0x85 => done(I::Convert(Kind::Int, Kind::Long), 1),
        0x87 => done(I::Convert(Kind::Int, Kind::Double), 1),
        0x88 => done(I::Convert(Kind::Long, Kind::Int), 1),
        0x8a => done(I::Convert(Kind::Long, Kind::Double), 1),
        0x8e => done(I::Convert(Kind::Double, Kind::Int), 1),
        0x8f => done(I::Convert(Kind::Double, Kind::Long), 1),
        0x94 => done(I::Lcmp, 1),
        0x97 => done(I::Dcmp(-1), 1),
        0x98 => done(I::Dcmp(1), 1),
        0x99..=0x9e => jump(I::If, cond(op - 0x99)),
        0x9f..=0xa4 => jump(I::IfIcmp, cond(op - 0x9f)),
        0xa7 => jump(|_, t| Insn::Goto(t), Cond::Eq),
        0xc6 => jump(|_, t| Insn::IfNull(t), Cond::Eq),
        0xac..=0xb0 => done(I::Return(Some(kind(op - 0xac))), 1),
        0xb1 => done(I::Return(None), 1),
        0xb2 => {
            let (target, ty) = ctx.field(u2(1)?, at)?;
            done(I::GetStatic(target, ty), 3)
        }
        0xb3 => {
            let (target, ty) = ctx.field(u2(1)?, at)?;
            if matches!(target, FieldTarget::Shim(_)) {
                return unmodelled("putstatic on a library field", ctx.method, at);
            }
            done(I::PutStatic(target, ty), 3)
        }
        0xb6 => done(I::InvokeVirtual(ctx.invoke(Access::Virtual, u2(1)?, at)?), 3),
        0xb7 => {
            let invoke = ctx.invoke(Access::Special, u2(1)?, at)?;
            if &*invoke.name != "<init>" {
                return unmodelled("invokespecial of a non-constructor", ctx.method, at);
            }
            done(I::InvokeSpecial(invoke), 3)
        }
        0xb8 => done(I::InvokeStatic(ctx.invoke(Access::Static, u2(1)?, at)?), 3),
        0xbb => {
            let class = ctx.class_operand(u2(1)?, at)?;
            if class.starts_with('[') {
                return reject(LoadCode::Instruction, ctx.method, at, "new of an array class");
            }
            if !shims::constructible(&class) {
                return unmodelled(format!("new {class}"), ctx.method, at);
            }
            done(I::New(class), 3)
        }
        0xbc => match array_type(u1(1)?) {
            Some(array) => done(I::NewArray(ctx.names.intern(array), None), 2),
            None if matches!(code.get(at + 1), Some(4 | 5 | 9)) => unmodelled("boolean, char or short array", ctx.method, at),
            None => reject(LoadCode::Instruction, ctx.method, at, "bad newarray type code"),
        },
        0xbd => {
            let element = ctx.class_operand(u2(1)?, at)?;
            // §4.9.1: the array made has at most 255 dimensions.
            if types::dimensions(&element) >= 255 {
                return reject(LoadCode::Instruction, ctx.method, at, "an array of more than 255 dimensions");
            }
            done(I::NewArray(ctx.names.array_of(&element), Some(element)), 3)
        }
        0xbe => done(I::ArrayLength, 1),
        0xbf => done(I::Athrow, 1),
        0xc0 => done(I::CheckCast(ctx.class_operand(u2(1)?, at)?), 3),
        0xc1 => done(I::InstanceOf(ctx.class_operand(u2(1)?, at)?), 3),
        0xc4 => {
            let inner = u1(1)?;
            let index = usize::from(u2(2)?);
            match inner {
                0x15..=0x19 => done(I::Load(kind(inner - 0x15), index), 4),
                0x36..=0x3a => done(I::Store(kind(inner - 0x36), index), 4),
                0x84 | 0xa9 => unmodelled(format!("wide {inner:#04x}"), ctx.method, at),
                _ => reject(LoadCode::Instruction, ctx.method, at, "wide before an instruction it cannot widen"),
            }
        }
        // Defined by §6.5 but not modelled (jsr, ret, switches, iinc, …).
        0x00..=0xc9 => unmodelled(format!("opcode {op:#04x}"), ctx.method, at),
        _ => reject(LoadCode::Instruction, ctx.method, at, format!("undefined opcode {op:#04x}")),
    }
}

/// The bytes one decoded instruction keeps: itself, its offset, its index entry
/// and the raw form it was decoded into first.
const INSN_BYTES: usize = 2 * std::mem::size_of::<Insn>() + 4 * std::mem::size_of::<usize>();

fn method(ctx: &mut Ctx<'_>, raw: &classfile::Method, header: &Method, budget: &mut Budget) -> Result<Method, LoadError> {
    let code = &raw.code.bytes;
    let (mut decoded, mut offsets, mut at) = (Vec::new(), Vec::new(), 0);
    while at < code.len() {
        budget.charge_work(1, &raw.name, at)?;
        budget.charge_memory(INSN_BYTES, &raw.name, at)?;
        let (insn, length) = one(ctx, code, at)?;
        offsets.push(at);
        decoded.push(insn);
        at += length;
    }
    if at != code.len() {
        return reject(LoadCode::Instruction, &raw.name, at, "the last instruction is truncated");
    }
    let index_of: HashMap<usize, usize> = offsets.iter().enumerate().map(|(i, o)| (*o, i)).collect();
    let boundary = |target: i64, from: usize| match usize::try_from(target).ok().and_then(|t| index_of.get(&t)) {
        Some(i) => Ok(*i),
        None => reject(LoadCode::BranchTarget, &raw.name, from, format!("target {target} is not an instruction")),
    };
    let mut insns = Vec::with_capacity(decoded.len());
    for (insn, from) in decoded.into_iter().zip(&offsets) {
        insns.push(match insn {
            Raw::Done(insn) => insn,
            Raw::Branch(make, c, relative) => make(c, boundary(*from as i64 + i64::from(relative), *from)?),
        });
    }
    let mut catches = Vec::new();
    for h in &raw.code.handlers {
        budget.charge_work(1, &raw.name, usize::from(h.start))?;
        budget.charge_memory(std::mem::size_of::<Catch>(), &raw.name, usize::from(h.start))?;
        let start = boundary(i64::from(h.start), usize::from(h.start))?;
        // `end` is exclusive and may be the code length.
        let end = if usize::from(h.end) == code.len() { insns.len() } else { boundary(i64::from(h.end), usize::from(h.end))? };
        if start >= end {
            return reject(LoadCode::BranchTarget, &raw.name, usize::from(h.start), "empty exception range");
        }
        let target = boundary(i64::from(h.target), usize::from(h.target))?;
        let class_name = if h.catch == 0 { ctx.names.intern(types::THROWABLE) } else { ctx.class_operand(h.catch, 0)? };
        match types::assignable(&class_name, types::THROWABLE, ctx.this_name) {
            Some(true) => {}
            Some(false) => return reject(LoadCode::Type, &raw.name, 0, format!("catch of non-throwable {class_name}")),
            None => return unmodelled(format!("catch of {class_name}"), &raw.name, 0),
        }
        catches.push(Catch { start, end, target, class: class_name, typed: h.catch != 0 });
    }
    Ok(Method {
        name: header.name.clone(),
        descriptor: header.descriptor.clone(),
        sig: header.sig.clone(),
        max_stack: usize::from(raw.code.max_stack),
        max_locals: usize::from(raw.code.max_locals),
        code: insns,
        offsets,
        catches,
    })
}

pub(crate) fn decode(file: &ClassFile, names: &mut Names, budget: &mut Budget) -> Result<Class, LoadError> {
    let mut class = Class { name: file.this_name.clone(), fields: Vec::new(), methods: Vec::new() };
    let name: &str = &class.name;
    if types::superclass(name).is_some() || name == types::OBJECT || name.starts_with('[') {
        return unmodelled(format!("a class that replaces {name}"), "", 0);
    }
    let (mut fields, mut methods) = (Members::new(), Members::new());
    for f in &file.fields {
        let Some(ty) = names.field(&f.descriptor) else {
            return reject(LoadCode::Descriptor, &f.name, 0, format!("bad field descriptor {}", f.descriptor));
        };
        fields.insert((key(&f.name), key(&f.descriptor)), class.fields.len());
        class.fields.push((f.name.clone(), ty));
    }
    // Headers first, so a call can resolve a method declared later.
    let mut headers = Vec::with_capacity(file.methods.len());
    for m in &file.methods {
        let Some(sig) = names.method(&m.descriptor) else {
            return reject(LoadCode::Descriptor, &m.name, 0, format!("bad method descriptor {}", m.descriptor));
        };
        methods.insert((key(&m.name), key(&m.descriptor)), headers.len());
        headers.push(Method {
            name: m.name.clone(),
            descriptor: m.descriptor.clone(),
            sig,
            max_stack: 0,
            max_locals: 0,
            code: Vec::new(),
            offsets: Vec::new(),
            catches: Vec::new(),
        });
    }
    for (raw, header) in file.methods.iter().zip(&headers) {
        let mut ctx =
            Ctx { file, this_name: &class.name, fields: &fields, methods: &methods, names: &mut *names, method: &raw.name };
        let decoded = method(&mut ctx, raw, header, budget)?;
        class.methods.push(decoded);
    }
    Ok(class)
}
