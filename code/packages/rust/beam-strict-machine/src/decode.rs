//! The `Code` chunk: compact terms and instructions.
//!
//! ## Compact terms
//!
//! Every operand starts with a byte whose low three bits are a tag:
//!
//! ```text
//!   u=0  i=1  a=2  x=3  y=4  f=5  h=6  z=7 (extended)
//!
//!   vvvv 0 ttt                 value 0..15
//!   vvv 01 ttt  vvvvvvvv       value 16..2047   (3 high bits here, 8 next)
//!   nnn 11 ttt  n+2 bytes      big-endian value; for `i`, two's complement
//! ```
//!
//! `nnn = 7` means the length itself follows as another `u` term. For `z`, the
//! value picks a sub-form; only 4 (a literal table index) is emitted by us.

use crate::chunks::Reader;
use crate::error::{reject, unmodelled, LoadCode, LoadError};

/// One modelled instruction form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    pub opcode: u8,
    pub name: &'static str,
    pub operands: u8,
}

macro_rules! forms {
    ($($op:literal $name:literal $n:literal,)*) => {
        /// The committed table of instruction forms the machine models
        /// (LANG110 SM12). Every other opcode is `Unmodelled`.
        pub const FORMS: &[Form] = &[$(Form { opcode: $op, name: $name, operands: $n }),*];
    };
}

forms! {
    1 "label" 1,
    2 "func_info" 3,
    3 "int_code_end" 0,
    4 "call" 2,
    7 "call_ext" 2,
    12 "allocate" 2,
    16 "test_heap" 2,
    18 "deallocate" 1,
    19 "return" 0,
    39 "is_lt" 3,
    40 "is_ge" 3,
    43 "is_eq_exact" 3,
    44 "is_ne_exact" 3,
    45 "is_integer" 2,
    52 "is_nil" 2,
    56 "is_nonempty_list" 2,
    61 "jump" 1,
    64 "move" 2,
    65 "get_list" 3,
    66 "get_tuple_element" 3,
    69 "put_list" 3,
    124 "gc_bif1" 5,
    125 "gc_bif2" 6,
}

/// The index into [`FORMS`] of `opcode`.
pub(crate) fn form_index(opcode: u8) -> Option<usize> {
    FORMS.iter().position(|f| f.opcode == opcode)
}

/// A register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reg {
    X(u8),
    Y(u8),
}

/// A value an instruction reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Src {
    Reg(Reg),
    Int(i128),
    /// Zero-based index into the atom table.
    Atom(u32),
    Nil,
    Literal(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Compare {
    Lt,
    Ge,
    ExactEq,
    ExactNe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypeTest {
    Integer,
    Nil,
    NonemptyList,
}

/// A decoded instruction. Labels in branch and call fields are label *numbers*
/// here; linking turns them into instruction indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Insn {
    Label(u32),
    FuncInfo { module: u32, function: u32, arity: u32 },
    IntCodeEnd,
    Call { arity: u32, target: u32 },
    CallExt { arity: u32, import: u32 },
    Allocate { slots: u32, live: u32 },
    TestHeap { words: u32, live: u32 },
    Deallocate { slots: u32 },
    Return,
    Compare { test: Compare, fail: u32, a: Src, b: Src },
    TypeTest { test: TypeTest, fail: u32, src: Src },
    Jump { target: u32 },
    Move { src: Src, dst: Reg },
    GetList { src: Src, head: Reg, tail: Reg },
    GetTupleElement { src: Src, index: u32, dst: Reg },
    PutList { head: Src, tail: Src, dst: Reg },
    /// `gc_bif1` and `gc_bif2`; `args[1]` is unused when `arity` is 1.
    GcBif { live: u32, import: u32, arity: u8, args: [Src; 2], dst: Reg },
}

#[derive(Debug, Clone, Copy)]
enum Term {
    U(u64),
    I(i128),
    Atom(u32),
    X(u64),
    Y(u64),
    F(u64),
    Literal(u64),
}

/// How long a big integer may be: what an `i128` holds.
const MAX_INT_BYTES: usize = 16;

/// One header and its value: the whole of every operand but the extended
/// form. It never calls itself, which is what keeps the decoder's stack flat
/// however the input nests.
fn raw(r: &mut Reader<'_>) -> Result<(u8, i128), LoadError> {
    let at = r.offset();
    let head = r.u8()?;
    let tag = head & 7;
    // Values above i128 and tags we never emit are refused below.
    let value: i128 = if head & 0x08 == 0 {
        i128::from(head >> 4)
    } else if head & 0x10 == 0 {
        i128::from(head >> 5) << 8 | i128::from(r.u8()?)
    } else {
        let len = match head >> 5 {
            7 => {
                let inner = r.u8()?;
                // The nested length is itself a small or medium `u`.
                let extra = if inner & 0x0f == 0 {
                    usize::from(inner >> 4)
                } else if inner & 0x1f == 0x08 {
                    usize::from(inner >> 5) << 8 | usize::from(r.u8()?)
                } else {
                    return reject(LoadCode::Instruction, at, "bad long-form length");
                };
                extra + 9
            }
            n => usize::from(n) + 2,
        };
        if len > MAX_INT_BYTES {
            return unmodelled("an integer operand wider than 128 bits", at);
        }
        let bytes = r.take(len)?;
        let mut v: u128 = if tag == 1 && bytes[0] & 0x80 != 0 { u128::MAX } else { 0 };
        for &b in bytes {
            v = v << 8 | u128::from(b);
        }
        match i128::try_from(v) {
            Ok(v) if tag != 1 => v,
            _ if tag == 1 => v as i128,
            _ => return unmodelled("an unsigned operand wider than 127 bits", at),
        }
    };
    Ok((tag, value))
}

/// The tag of `u` in [`raw`]'s result.
const TAG_U: u8 = 0;

/// One operand.
///
/// ```text
///   u i a x y f h        header [bytes]
///   z 4 (literal)        header  u-term        <- exactly one more raw read
/// ```
fn compact(r: &mut Reader<'_>) -> Result<Term, LoadError> {
    let at = r.offset();
    let (tag, value) = raw(r)?;
    let index = |value: i128| match u64::try_from(value) {
        Ok(v) => Ok(v),
        Err(_) => reject(LoadCode::Instruction, at, "an index does not fit 64 bits"),
    };
    Ok(match tag {
        TAG_U => Term::U(index(value)?),
        1 => Term::I(value),
        2 => Term::Atom(match u32::try_from(value) {
            Ok(v) => v,
            Err(_) => return reject(LoadCode::Index, at, "atom index out of range"),
        }),
        3 => Term::X(index(value)?),
        4 => Term::Y(index(value)?),
        5 => Term::F(index(value)?),
        // The inner term must be a `u`; `raw` reads it without recursing, so
        // a chain of literal headers is refused at the second one.
        7 if value == 4 => match raw(r)? {
            (TAG_U, i) => Term::Literal(index(i)?),
            _ => return reject(LoadCode::Instruction, at, "a literal index must be `u`"),
        },
        7 => return unmodelled(format!("extended operand {value}"), at),
        _ => return unmodelled("the character operand tag", at),
    })
}

/// What an operand may refer to.
pub(crate) struct Tables {
    pub atoms: u32,
    pub literals: u32,
}

struct Operands<'a, 'b> {
    r: &'a mut Reader<'b>,
    tables: &'a Tables,
}

impl Operands<'_, '_> {
    fn number(&mut self) -> Result<u32, LoadError> {
        let at = self.r.offset();
        match compact(self.r)? {
            Term::U(v) if v <= u64::from(u32::MAX) => Ok(v as u32),
            _ => reject(LoadCode::Instruction, at, "expected a `u` operand"),
        }
    }

    fn label(&mut self) -> Result<u32, LoadError> {
        let at = self.r.offset();
        match compact(self.r)? {
            Term::F(v) if v <= u64::from(u32::MAX) => Ok(v as u32),
            _ => reject(LoadCode::Instruction, at, "expected an `f` label"),
        }
    }

    fn atom(&mut self) -> Result<u32, LoadError> {
        let at = self.r.offset();
        match compact(self.r)? {
            Term::Atom(i) if i >= 1 && i <= self.tables.atoms => Ok(i - 1),
            _ => reject(LoadCode::Index, at, "expected an atom in the table"),
        }
    }

    fn register(&self, term: Term, at: usize) -> Result<Option<Reg>, LoadError> {
        let narrow = |i: u64| match u8::try_from(i) {
            Ok(i) if i < 255 => Ok(i),
            _ => reject(LoadCode::Register, at, format!("register {i} is out of range")),
        };
        Ok(match term {
            Term::X(i) => Some(Reg::X(narrow(i)?)),
            Term::Y(i) => Some(Reg::Y(narrow(i)?)),
            _ => None,
        })
    }

    fn dst(&mut self) -> Result<Reg, LoadError> {
        let at = self.r.offset();
        let term = compact(self.r)?;
        match self.register(term, at)? {
            Some(r) => Ok(r),
            None => reject(LoadCode::Instruction, at, "a destination must be a register"),
        }
    }

    fn src(&mut self) -> Result<Src, LoadError> {
        let at = self.r.offset();
        let term = compact(self.r)?;
        if let Some(r) = self.register(term, at)? {
            return Ok(Src::Reg(r));
        }
        Ok(match term {
            Term::I(v) => Src::Int(v),
            Term::Atom(0) => Src::Nil,
            Term::Atom(i) if i <= self.tables.atoms => Src::Atom(i - 1),
            Term::Atom(i) => return reject(LoadCode::Index, at, format!("atom {i} is not in the table")),
            Term::Literal(i) if i < u64::from(self.tables.literals) => Src::Literal(i as u32),
            Term::Literal(i) => return reject(LoadCode::Index, at, format!("literal {i} is not in the table")),
            _ => return reject(LoadCode::Instruction, at, "expected a value operand"),
        })
    }
}

/// Decode one instruction; also returns its opcode.
pub(crate) fn instruction(r: &mut Reader<'_>, tables: &Tables) -> Result<(u8, Insn), LoadError> {
    let at = r.offset();
    let opcode = r.u8()?;
    if form_index(opcode).is_none() {
        return unmodelled(format!("opcode {opcode}"), at);
    }
    let mut o = Operands { r, tables };
    let insn = match opcode {
        1 => Insn::Label(o.number()?),
        2 => Insn::FuncInfo { module: o.atom()?, function: o.atom()?, arity: o.number()? },
        3 => Insn::IntCodeEnd,
        4 => Insn::Call { arity: o.number()?, target: o.label()? },
        7 => Insn::CallExt { arity: o.number()?, import: o.number()? },
        12 => Insn::Allocate { slots: o.number()?, live: o.number()? },
        16 => Insn::TestHeap { words: o.number()?, live: o.number()? },
        18 => Insn::Deallocate { slots: o.number()? },
        19 => Insn::Return,
        39 | 40 | 43 | 44 => {
            let test = match opcode {
                39 => Compare::Lt,
                40 => Compare::Ge,
                43 => Compare::ExactEq,
                _ => Compare::ExactNe,
            };
            Insn::Compare { test, fail: o.label()?, a: o.src()?, b: o.src()? }
        }
        45 | 52 | 56 => {
            let test = match opcode {
                45 => TypeTest::Integer,
                52 => TypeTest::Nil,
                _ => TypeTest::NonemptyList,
            };
            Insn::TypeTest { test, fail: o.label()?, src: o.src()? }
        }
        61 => Insn::Jump { target: o.label()? },
        64 => Insn::Move { src: o.src()?, dst: o.dst()? },
        65 => Insn::GetList { src: o.src()?, head: o.dst()?, tail: o.dst()? },
        66 => Insn::GetTupleElement { src: o.src()?, index: o.number()?, dst: o.dst()? },
        69 => Insn::PutList { head: o.src()?, tail: o.src()?, dst: o.dst()? },
        124 | 125 => {
            // A non-zero fail label makes a BIF error a branch; we never emit it.
            if o.label()? != 0 {
                return unmodelled("a gc_bif with a fail label", at);
            }
            let live = o.number()?;
            let import = o.number()?;
            let arity = if opcode == 124 { 1 } else { 2 };
            let first = o.src()?;
            let second = if arity == 2 { o.src()? } else { Src::Nil };
            Insn::GcBif { live, import, arity, args: [first, second], dst: o.dst()? }
        }
        _ => return unmodelled(format!("opcode {opcode}"), at),
    };
    Ok((opcode, insn))
}
