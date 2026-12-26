//! The interpreter. It runs only modules the verifier accepted, but still
//! answers every surprise with a typed outcome, never a panic (SM06).
//!
//! ## Outcomes
//!
//! | outcome      | meaning                                                    |
//! |--------------|------------------------------------------------------------|
//! | `Completed`  | the entry method returned                                  |
//! | `Threw`      | the program's own `throw`: this is how traps are emitted   |
//! | `Fault`      | a platform exception no check raised (a missing check)     |
//! | `Limit`      | the step budget, memory ceiling or frame limit             |
//! | `Unmodelled` | something only visible at run time that we do not model     |
//!
//! ## Numbers
//!
//! `int32` and `int64` wrap in two's complement; only the `.ovf` forms trap.
//! `F` carries its width. ECMA-335 III §1.1.1 leaves the evaluation
//! precision of `F` open; CoreCLR on x86-64 does `float32 op float32` in
//! single precision, so a value that came from a `float32` is tagged and each
//! result of two such values is rounded to single. Anything mixed with a
//! `float64` is computed in binary64. (The tag travels with the value, not
//! with a static stack type; the back end never leaves a float on the stack
//! across a branch, where a JIT would have to pick one width.) A NaN *made* by arithmetic on non-NaN inputs is
//! normalised to x86-64's default NaN (sign bit set), which is what CoreCLR
//! produces on the pinned host, so the result does not depend on ours.
//!
//! ## Memory
//!
//! There is no collector. Every object, frame and output byte is charged to
//! the ceiling, so a run cannot use unbounded host memory.

use crate::ast::*;
use crate::float_text::dotnet_round_trip;
use crate::shims::Shim;
use crate::verify::reference_assignable;
use std::collections::HashMap;
use std::rc::Rc;

/// Where the program's input comes from (SM16).
pub trait ByteInput {
    /// The next byte, or `None` at end of input.
    fn read_byte(&mut self) -> Option<u8>;
}

/// Where `stdout` or `stderr` bytes go.
pub trait ByteOutput {
    /// Append bytes.
    fn write(&mut self, bytes: &[u8]);
}

impl ByteInput for &[u8] {
    fn read_byte(&mut self) -> Option<u8> {
        let (&first, rest) = self.split_first()?;
        *self = rest;
        Some(first)
    }
}

impl ByteOutput for Vec<u8> {
    fn write(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}

/// The injected streams.
pub struct Host<'a> {
    /// Standard input.
    pub stdin: &'a mut dyn ByteInput,
    /// Standard output.
    pub stdout: &'a mut dyn ByteOutput,
    /// Standard error.
    pub stderr: &'a mut dyn ByteOutput,
}

/// Bounds on one run (SM18). There is deliberately no `Default`.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Instructions executed.
    pub steps: u64,
    /// Bytes of objects, frames and output.
    pub memory: usize,
    /// Call depth.
    pub frames: usize,
}

/// Which limit was hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    /// Too many instructions.
    Steps,
    /// Too much memory.
    Memory,
    /// Too deep.
    Frames,
}

/// The platform exception CoreCLR would raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// `DivideByZeroException`
    DivideByZero,
    /// `OverflowException`
    Overflow,
    /// `IndexOutOfRangeException`
    IndexOutOfRange,
    /// `ArgumentOutOfRangeException`
    ArgumentOutOfRange,
    /// `NullReferenceException`
    NullReference,
    /// `InvalidCastException`
    InvalidCast,
    /// `ArrayTypeMismatchException`
    ArrayTypeMismatch,
    /// `FormatException`
    Format,
    /// `ArgumentNullException`
    ArgumentNull,
    /// The specification leaves the result open (SM14): a shift of the width
    /// or more, or an out-of-range float conversion without `.ovf`.
    Unspecified,
    /// A verified module reached an impossible state: a machine defect.
    Internal,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The entry point returned.
    Completed,
    /// `throw` of a `System.Exception`; the message it was built with.
    Threw(String),
    /// A platform exception.
    Fault(Fault),
    /// A limit.
    Limit(LimitKind),
    /// Behaviour the machine does not model, found while running.
    Unmodelled(&'static str),
}

/// The outcome and where it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// How it ended.
    pub outcome: Outcome,
    /// Instructions executed.
    pub steps: u64,
    /// The method running at the end.
    pub method: String,
    /// Its source line.
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Val {
    I4(i32),
    I8(i64),
    Nat(i64),
    F(f64),
    /// An `F` value of single precision, held already rounded.
    R4(f64),
    Null,
    Ref(usize),
    /// The address of a local in frame `frame`. Pointers only travel down the
    /// stack: the loader refuses byref fields and returns, and the verifier
    /// refuses to store or box one, so the frame is alive.
    Ptr {
        frame: usize,
        slot: usize,
    },
}

#[derive(Debug)]
enum Obj {
    Str(Rc<[u16]>),
    Array(Ty, Vec<Val>),
    BoxedI4(i32),
    Exception(Vec<u16>),
    /// `Console.Out` (false) or `Console.Error` (true).
    Writer(bool),
    Reader,
    Stream,
    Culture,
    Latin1,
}

struct Frame {
    method: usize,
    pc: usize,
    args: Vec<Val>,
    locals: Vec<Val>,
    stack: Vec<Val>,
}

struct Machine<'m, 'h> {
    module: &'m Module,
    host: Host<'h>,
    limits: Limits,
    heap: Vec<Obj>,
    /// `ldstr` literals are interned, so the same literal is the same object.
    interned: HashMap<&'m [u16], Val>,
    used: usize,
    frames: Vec<Frame>,
    statics: Vec<Val>,
    latin1_input: bool,
    /// One byte of lookahead for `Peek` and `\r\n`.
    pushed: Option<u8>,
}

/// Early exit from a step.
type Step<T> = Result<T, Outcome>;

/// What one frame of `m` costs against the memory ceiling: its arguments,
/// locals, a header, and the `.maxstack` evaluation slots it may fill.
fn frame_bytes(m: &Method) -> usize {
    (m.locals.len() + m.params.len() + m.maxstack + 4) * std::mem::size_of::<Val>()
}

const FAULT_INTERNAL: Outcome = Outcome::Fault(Fault::Internal);

fn zero(ty: &Ty) -> Val {
    match ty {
        Ty::Bool | Ty::Char | Ty::UInt8 | Ty::Int32 => Val::I4(0),
        Ty::Int64 => Val::I8(0),
        Ty::Float32 => Val::R4(0.0),
        Ty::Float64 => Val::F(0.0),
        _ => Val::Null,
    }
}

/// What a location of type `ty` keeps of a stack value.
fn narrow(ty: &Ty, v: Val) -> Val {
    match (ty, v) {
        (Ty::UInt8 | Ty::Bool, Val::I4(n)) => Val::I4(n & 0xFF),
        (Ty::Char, Val::I4(n)) => Val::I4(n & 0xFFFF),
        (Ty::Float32, Val::F(x) | Val::R4(x)) => single(x),
        (Ty::Float64, Val::R4(x)) => Val::F(x),
        _ => v,
    }
}

/// Round to single precision. For `+ - * /` of two singles, rounding the
/// binary64 result gives exactly the single-precision result (53 >= 2*24+2
/// bits, so there is no double-rounding error).
fn single(x: f64) -> Val {
    Val::R4(f64::from(x as f32))
}

fn float_binop(op: BinOp, a: f64, b: f64) -> Step<f64> {
    let r = match op {
        BinOp::Add => a + b,
        BinOp::Sub => a - b,
        BinOp::Mul => a * b,
        BinOp::Div => a / b,
        BinOp::Rem => a % b,
        _ => return Err(FAULT_INTERNAL),
    };
    Ok(float_result(a, b, r))
}

/// The x86-64 default NaN.
fn made_nan() -> f64 {
    f64::from_bits(0xFFF8_0000_0000_0000)
}

fn float_result(a: f64, b: f64, r: f64) -> f64 {
    if r.is_nan() && !a.is_nan() && !b.is_nan() {
        made_nan()
    } else {
        r
    }
}

macro_rules! integer_binop {
    ($name:ident, $t:ty) => {
        fn $name(op: BinOp, a: $t, b: $t) -> Step<$t> {
            let over = Outcome::Fault(Fault::Overflow);
            Ok(match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
                BinOp::AddOvf => a.checked_add(b).ok_or(over)?,
                BinOp::SubOvf => a.checked_sub(b).ok_or(over)?,
                BinOp::MulOvf => a.checked_mul(b).ok_or(over)?,
                // x86-64 raises on MIN / -1 and MIN % -1, and CoreCLR reports
                // it as an overflow.
                BinOp::Div | BinOp::Rem => {
                    if b == 0 {
                        return Err(Outcome::Fault(Fault::DivideByZero));
                    }
                    let r = if op == BinOp::Div {
                        a.checked_div(b)
                    } else {
                        a.checked_rem(b)
                    };
                    r.ok_or(over)?
                }
            })
        }
    };
}
integer_binop!(binop_i4, i32);
integer_binop!(binop_i8, i64);

fn binop(op: BinOp, a: Val, b: Val) -> Step<Val> {
    Ok(match (a, b) {
        (Val::I4(a), Val::I4(b)) => Val::I4(binop_i4(op, a, b)?),
        (Val::I8(a), Val::I8(b)) => Val::I8(binop_i8(op, a, b)?),
        (Val::Nat(a), Val::Nat(b)) => Val::Nat(binop_i8(op, a, b)?),
        (Val::Nat(a), Val::I4(b)) => Val::Nat(binop_i8(op, a, i64::from(b))?),
        (Val::I4(a), Val::Nat(b)) => Val::Nat(binop_i8(op, i64::from(a), b)?),
        (Val::R4(a), Val::R4(b)) => single(float_binop(op, a, b)?),
        (Val::F(a) | Val::R4(a), Val::F(b) | Val::R4(b)) => Val::F(float_binop(op, a, b)?),
        _ => return Err(FAULT_INTERNAL),
    })
}

/// Partition III §1.5. For floats, the `.un` forms are true when unordered;
/// for integers they compare as unsigned.
fn compare(cmp: Cmp, a: Val, b: Val) -> Step<bool> {
    fn ints(cmp: Cmp, a: i64, b: i64, ua: u64, ub: u64) -> bool {
        match cmp {
            Cmp::Eq => a == b,
            Cmp::NeUn => a != b,
            Cmp::Gt => a > b,
            Cmp::Lt => a < b,
            Cmp::Ge => a >= b,
            Cmp::GtUn => ua > ub,
            Cmp::LtUn => ua < ub,
            Cmp::LeUn => ua <= ub,
        }
    }
    let wide = |v: Val| match v {
        Val::I4(n) => Some(i64::from(n)),
        Val::I8(n) | Val::Nat(n) => Some(n),
        _ => None,
    };
    Ok(match (a, b) {
        (Val::I4(a), Val::I4(b)) => ints(
            cmp,
            i64::from(a),
            i64::from(b),
            u64::from(a as u32),
            u64::from(b as u32),
        ),
        (Val::F(a) | Val::R4(a), Val::F(b) | Val::R4(b)) => match cmp {
            Cmp::Eq => a == b,
            Cmp::Gt => a > b,
            Cmp::Lt => a < b,
            Cmp::Ge => a >= b,
            Cmp::NeUn => a != b,
            Cmp::GtUn => a.partial_cmp(&b).is_none_or(|o| o.is_gt()),
            Cmp::LtUn => a.partial_cmp(&b).is_none_or(|o| o.is_lt()),
            Cmp::LeUn => a.partial_cmp(&b).is_none_or(|o| o.is_le()),
        },
        (Val::Ref(_) | Val::Null, Val::Ref(_) | Val::Null) => match cmp {
            Cmp::Eq => a == b,
            Cmp::NeUn => a != b,
            Cmp::GtUn => a != Val::Null && b == Val::Null,
            _ => return Err(FAULT_INTERNAL),
        },
        // `int32` against `native int`. Signed forms sign-extend the `int32`.
        // For the `.un` forms runtimes have differed on sign or zero
        // extension, and the two only disagree when the `int32` is negative,
        // so that case is refused. The back end never emits it (`ldlen` is
        // followed by `conv.i4`).
        (Val::I4(n), Val::Nat(_)) | (Val::Nat(_), Val::I4(n))
            if n < 0 && matches!(cmp, Cmp::GtUn | Cmp::LtUn | Cmp::LeUn | Cmp::NeUn) =>
        {
            return Err(Outcome::Unmodelled(
                "unsigned comparison of a negative int32 with native int",
            ))
        }
        _ => {
            let (a, b) = wide(a).zip(wide(b)).ok_or(FAULT_INTERNAL)?;
            ints(cmp, a, b, a as u64, b as u64)
        }
    })
}

fn convert(conv: Conv, v: Val) -> Step<Val> {
    // An integer source, sign-extended; `None` for a float.
    let int = match v {
        Val::I4(n) => Some(i64::from(n)),
        Val::I8(n) | Val::Nat(n) => Some(n),
        Val::F(_) | Val::R4(_) => None,
        _ => return Err(FAULT_INTERNAL),
    };
    if conv == Conv::R8 {
        return Ok(Val::F(match (int, v) {
            (Some(n), _) => n as f64,
            (None, Val::F(x) | Val::R4(x)) => x,
            _ => return Err(FAULT_INTERNAL),
        }));
    }
    let (lo, hi): (i64, i64) = match conv {
        Conv::I4 | Conv::OvfI4 => (i32::MIN.into(), i32::MAX.into()),
        Conv::U1 => (0, u8::MAX.into()),
        Conv::U2 => (0, u16::MAX.into()),
        _ => (i64::MIN, i64::MAX),
    };
    let checked = matches!(conv, Conv::OvfI4 | Conv::OvfI8);
    let n = match (int, v) {
        (Some(n), _) => {
            if checked && !(lo..=hi).contains(&n) {
                return Err(Outcome::Fault(Fault::Overflow));
            }
            n
        }
        // Float to integer truncates toward zero; out of range has no
        // defined result without `.ovf`.
        (None, Val::F(x) | Val::R4(x)) => {
            let t = x.trunc();
            // `hi + 1` is a power of two, so it is exact as a double.
            let inside = t >= lo as f64 && t < (hi as f64) + 1.0;
            if !inside {
                return Err(Outcome::Fault(if checked {
                    Fault::Overflow
                } else {
                    Fault::Unspecified
                }));
            }
            t as i64
        }
        _ => return Err(FAULT_INTERNAL),
    };
    Ok(match conv {
        Conv::I4 | Conv::OvfI4 => Val::I4(n as i32),
        Conv::U1 => Val::I4(i32::from(n as u8)),
        Conv::U2 => Val::I4(i32::from(n as u16)),
        _ => Val::I8(n),
    })
}

/// What `NumberStyles.Integer` parsing finds. .NET tells a bad format from a
/// number too large to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parsed {
    Value(i128),
    Format,
    Overflow,
}

/// `NumberStyles.Integer`: white space, a sign, digits, white space, then
/// optional NULs. A value beyond `i128` is `Overflow`, like any other value
/// too wide for its target.
fn parse_integer(text: &[u16]) -> Parsed {
    let Ok(s) = char::decode_utf16(text.iter().copied()).collect::<Result<String, _>>() else {
        return Parsed::Format;
    };
    let white = |c: char| c == ' ' || ('\t'..='\r').contains(&c);
    let s = s.trim_end_matches('\0').trim_matches(white);
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Parsed::Format;
    }
    s.parse().map_or(Parsed::Overflow, Parsed::Value)
}

/// `String.CompareOrdinal`'s value on .NET 9, x86-64.
///
/// Where the strings differ inside the shorter length, it is the difference of
/// those chars. Where one is a prefix of the other, .NET compares several chars
/// at a time and, for an empty or odd-length prefix, reads the shorter string's
/// NUL terminator: the result is then the longer string's next char, not the
/// length difference.
///
/// | a      | b     | value                 |
/// |--------|-------|-----------------------|
/// | `abcd` | `a`   | `'b'` = 98            |
/// | `abc`  | `ab`  | 1 (the length)        |
/// | `abcd` | `abc` | `'d'` = 100           |
///
/// `lang-aot`'s differential checks this against real `dotnet`.
fn ordinal_difference(a: &[u16], b: &[u16]) -> i32 {
    if let Some((&x, &y)) = a.iter().zip(b).find(|(x, y)| x != y) {
        return i32::from(x) - i32::from(y);
    }
    let prefix = a.len().min(b.len());
    if prefix == 0 || prefix % 2 == 1 {
        let next = |s: &[u16]| s.get(prefix).copied().map_or(0, i32::from);
        let difference = next(a) - next(b);
        if difference != 0 {
            return difference;
        }
    }
    // Strings are far shorter than `i32::MAX` under any memory ceiling.
    a.len() as i32 - b.len() as i32
}

pub(crate) fn run(module: &Module, host: Host<'_>, limits: Limits) -> Report {
    let mut m = Machine {
        module,
        host,
        limits,
        heap: Vec::new(),
        interned: HashMap::new(),
        used: 0,
        frames: Vec::new(),
        statics: module.fields.iter().map(zero).collect(),
        latin1_input: false,
        pushed: None,
    };
    let mut steps = 0;
    let mut at = (module.entry, 0usize);
    let outcome = match m.enter(module.entry, Vec::new()) {
        Err(o) => o,
        Ok(()) => loop {
            let Some(frame) = m.frames.last() else {
                break Outcome::Completed;
            };
            at = (frame.method, frame.pc);
            if steps >= limits.steps {
                break Outcome::Limit(LimitKind::Steps);
            }
            steps += 1;
            if let Err(o) = m.step() {
                break o;
            }
        },
    };
    let method = &module.methods[at.0];
    let line = method.code.get(at.1).map_or(method.line, |i| i.line);
    Report {
        outcome,
        steps,
        method: method.name.clone(),
        line,
    }
}

impl Machine<'_, '_> {
    fn charge(&mut self, bytes: usize) -> Step<()> {
        self.used = self.used.saturating_add(bytes);
        if self.used > self.limits.memory {
            Err(Outcome::Limit(LimitKind::Memory))
        } else {
            Ok(())
        }
    }

    fn alloc(&mut self, obj: Obj) -> Step<Val> {
        let size = match &obj {
            Obj::Str(s) => s.len().saturating_mul(2),
            Obj::Exception(s) => s.len().saturating_mul(2),
            // Arrays are charged by `newarr`, before they are built.
            _ => 0,
        };
        self.charge(size.saturating_add(16))?;
        self.heap.push(obj);
        Ok(Val::Ref(self.heap.len() - 1))
    }

    fn text(&mut self, units: Vec<u16>) -> Step<Val> {
        self.alloc(Obj::Str(units.into()))
    }

    fn object(&self, v: Val) -> Step<&Obj> {
        match v {
            Val::Ref(i) => self.heap.get(i).ok_or(FAULT_INTERNAL),
            Val::Null => Err(Outcome::Fault(Fault::NullReference)),
            _ => Err(FAULT_INTERNAL),
        }
    }

    /// A string argument; null is `NullReferenceException`.
    fn units(&self, v: Val) -> Step<Rc<[u16]>> {
        match self.object(v)? {
            Obj::Str(s) => Ok(Rc::clone(s)),
            _ => Err(FAULT_INTERNAL),
        }
    }

    /// A string argument that .NET accepts as null (`Concat`, `Write`).
    fn units_or_empty(&self, v: Val) -> Step<Rc<[u16]>> {
        if v == Val::Null {
            Ok(Rc::from([]))
        } else {
            self.units(v)
        }
    }

    fn enter(&mut self, method: usize, args: Vec<Val>) -> Step<()> {
        if self.frames.len() >= self.limits.frames {
            return Err(Outcome::Limit(LimitKind::Frames));
        }
        let m = &self.module.methods[method];
        self.charge(frame_bytes(m))?;
        let locals = m.locals.iter().map(zero).collect();
        self.frames.push(Frame {
            method,
            pc: 0,
            args,
            locals,
            stack: Vec::new(),
        });
        Ok(())
    }

    fn frame(&mut self) -> Step<&mut Frame> {
        self.frames.last_mut().ok_or(FAULT_INTERNAL)
    }

    fn pop(&mut self) -> Step<Val> {
        self.frame()?.stack.pop().ok_or(FAULT_INTERNAL)
    }

    fn push(&mut self, v: Val) -> Step<()> {
        self.frame()?.stack.push(v);
        Ok(())
    }

    fn pop_i4(&mut self) -> Step<i32> {
        match self.pop()? {
            Val::I4(n) => Ok(n),
            _ => Err(FAULT_INTERNAL),
        }
    }

    fn pop_index(&mut self) -> Step<i64> {
        match self.pop()? {
            Val::I4(n) => Ok(n.into()),
            Val::Nat(n) => Ok(n),
            _ => Err(FAULT_INTERNAL),
        }
    }

    fn step(&mut self) -> Step<()> {
        let module = self.module;
        let frame = self.frame()?;
        let method = &module.methods[frame.method];
        let pc = frame.pc;
        let instr = method.code.get(pc).ok_or(FAULT_INTERNAL)?;
        frame.pc = pc + 1;
        match &instr.op {
            Op::LdArg(i) => {
                let v = frame.args[*i];
                frame.stack.push(v);
            }
            Op::StArg(i) => {
                let v = frame.stack.pop().ok_or(FAULT_INTERNAL)?;
                frame.args[*i] = narrow(&method.params[*i], v);
            }
            Op::LdLoc(i) => {
                let v = frame.locals[*i];
                frame.stack.push(v);
            }
            Op::StLoc(i) => {
                let v = frame.stack.pop().ok_or(FAULT_INTERNAL)?;
                frame.locals[*i] = narrow(&method.locals[*i], v);
            }
            Op::LdLocA(i) => {
                let slot = *i;
                let frame = self.frames.len() - 1;
                self.push(Val::Ptr { frame, slot })?;
            }
            Op::LdcI4(n) => self.push(Val::I4(*n))?,
            Op::LdcI8(n) => self.push(Val::I8(*n))?,
            Op::LdcR4(x) => self.push(Val::R4(f64::from(*x)))?,
            Op::LdcR8(x) => self.push(Val::F(*x))?,
            Op::LdStr(units) => {
                let v = match self.interned.get(units.as_slice()) {
                    Some(&v) => v,
                    None => {
                        let v = self.text(units.clone())?;
                        self.interned.insert(units, v);
                        v
                    }
                };
                self.push(v)?;
            }
            Op::LdNull => self.push(Val::Null)?,
            Op::Bin(op) => {
                let b = self.pop()?;
                let a = self.pop()?;
                self.push(binop(*op, a, b)?)?;
            }
            Op::Shift(op) => {
                let amount = self.pop_index()?;
                let value = self.pop()?;
                let width = if matches!(value, Val::I4(_)) { 32 } else { 64 };
                if !(0..width).contains(&amount) {
                    return Err(Outcome::Fault(Fault::Unspecified));
                }
                let k = amount as u32;
                let wide = |x: i64| match op {
                    ShiftOp::Shl => x << k,
                    ShiftOp::Shr => x >> k,
                    ShiftOp::ShrUn => ((x as u64) >> k) as i64,
                };
                let result = match value {
                    Val::I4(x) => Val::I4(match op {
                        ShiftOp::Shl => x << k,
                        ShiftOp::Shr => x >> k,
                        ShiftOp::ShrUn => ((x as u32) >> k) as i32,
                    }),
                    Val::I8(x) => Val::I8(wide(x)),
                    Val::Nat(x) => Val::Nat(wide(x)),
                    _ => return Err(FAULT_INTERNAL),
                };
                self.push(result)?;
            }
            Op::Neg => {
                let v = match self.pop()? {
                    Val::I4(x) => Val::I4(x.wrapping_neg()),
                    Val::I8(x) => Val::I8(x.wrapping_neg()),
                    Val::Nat(x) => Val::Nat(x.wrapping_neg()),
                    Val::F(x) => Val::F(-x),
                    Val::R4(x) => Val::R4(-x),
                    _ => return Err(FAULT_INTERNAL),
                };
                self.push(v)?;
            }
            Op::Not => {
                let v = match self.pop()? {
                    Val::I4(x) => Val::I4(!x),
                    Val::I8(x) => Val::I8(!x),
                    Val::Nat(x) => Val::Nat(!x),
                    _ => return Err(FAULT_INTERNAL),
                };
                self.push(v)?;
            }
            Op::Compare(cmp) => {
                let b = self.pop()?;
                let a = self.pop()?;
                let r = compare(*cmp, a, b)?;
                self.push(Val::I4(r.into()))?;
            }
            Op::Br(t) => self.frame()?.pc = *t,
            Op::BrTrue(t) | Op::BrFalse(t) => {
                let truthy = !matches!(
                    self.pop()?,
                    Val::I4(0) | Val::I8(0) | Val::Nat(0) | Val::Null
                );
                if truthy == matches!(instr.op, Op::BrTrue(_)) {
                    self.frame()?.pc = *t;
                }
            }
            Op::BrCmp(cmp, t) => {
                let b = self.pop()?;
                let a = self.pop()?;
                if compare(*cmp, a, b)? {
                    self.frame()?.pc = *t;
                }
            }
            Op::Conv(conv) => {
                let v = self.pop()?;
                self.push(convert(*conv, v)?)?;
            }
            Op::Pop => {
                self.pop()?;
            }
            Op::Ret => {
                let result = if method.ret == Ty::Void {
                    None
                } else {
                    Some(narrow(&method.ret, self.pop()?))
                };
                if let Some(done) = self.frames.pop() {
                    let size = frame_bytes(&module.methods[done.method]);
                    self.used = self.used.saturating_sub(size);
                }
                if let Some(v) = result {
                    self.push(v)?;
                }
            }
            Op::Throw => {
                let v = self.pop()?;
                return Err(match self.object(v)? {
                    Obj::Exception(m) => Outcome::Threw(String::from_utf16_lossy(m)),
                    _ => Outcome::Unmodelled("throw of an object that is not System.Exception"),
                });
            }
            Op::Call(Callee::Method(index)) => {
                let target = &module.methods[*index];
                let stack = &mut self.frame()?.stack;
                let from = stack
                    .len()
                    .checked_sub(target.params.len())
                    .ok_or(FAULT_INTERNAL)?;
                let args = stack.split_off(from);
                let args = target
                    .params
                    .iter()
                    .zip(args)
                    .map(|(t, v)| narrow(t, v))
                    .collect();
                self.enter(*index, args)?;
            }
            Op::Call(Callee::Shim(shim)) => self.shim(*shim)?,
            Op::NewException => {
                let message = self.pop()?;
                let message = self.units_or_empty(message)?;
                let v = self.alloc(Obj::Exception(message.to_vec()))?;
                self.push(v)?;
            }
            Op::Box(_) => {
                let n = self.pop_i4()?;
                let v = self.alloc(Obj::BoxedI4(n))?;
                self.push(v)?;
            }
            Op::UnboxAny(_) => {
                let v = self.pop()?;
                let n = match self.object(v)? {
                    Obj::BoxedI4(n) => *n,
                    _ => return Err(Outcome::Fault(Fault::InvalidCast)),
                };
                self.push(Val::I4(n))?;
            }
            Op::CastClass(_) | Op::IsInst(_) => {
                let v = self.pop()?;
                let is_object_array = v != Val::Null
                    && matches!(self.object(v)?, Obj::Array(e, _) if e.is_reference());
                if matches!(instr.op, Op::IsInst(_)) {
                    self.push(if is_object_array { v } else { Val::Null })?;
                } else if is_object_array || v == Val::Null {
                    self.push(v)?;
                } else {
                    return Err(Outcome::Fault(Fault::InvalidCast));
                }
            }
            Op::NewArr(ty) => {
                let count = self.pop_index()?;
                let count = usize::try_from(count).map_err(|_| Outcome::Fault(Fault::Overflow))?;
                self.charge(count.saturating_mul(std::mem::size_of::<Val>()))?;
                let v = self.alloc(Obj::Array(ty.clone(), vec![zero(ty); count]))?;
                self.push(v)?;
            }
            Op::LdLen => {
                let v = self.pop()?;
                let n = match self.object(v)? {
                    Obj::Array(_, items) => items.len() as i64,
                    _ => return Err(FAULT_INTERNAL),
                };
                self.push(Val::Nat(n))?;
            }
            Op::LdElem(elem) => {
                let index = self.pop_index()?;
                let array = self.pop()?;
                let v = match self.object(array)? {
                    Obj::Array(_, items) => *usize::try_from(index)
                        .ok()
                        .and_then(|i| items.get(i))
                        .ok_or(Outcome::Fault(Fault::IndexOutOfRange))?,
                    _ => return Err(FAULT_INTERNAL),
                };
                // `ldelem.u1` zero-extends; the store already masked.
                debug_assert!(*elem != Elem::U1 || matches!(v, Val::I4(0..=255)));
                self.push(v)?;
            }
            Op::StElem(_) => {
                let value = self.pop()?;
                let index = self.pop_index()?;
                let array = self.pop()?;
                let ty = match self.object(array)? {
                    Obj::Array(ty, _) => ty.clone(),
                    _ => return Err(FAULT_INTERNAL),
                };
                if ty.is_reference() && value != Val::Null {
                    // Array covariance: a `string[]` fits an `object[]`
                    // element (ECMA-335 I §8.7.1).
                    let fits = match self.object(value)? {
                        _ if ty == Ty::Object => true,
                        Obj::Str(_) => ty == Ty::String,
                        Obj::Array(e, _) => {
                            reference_assignable(&Ty::Array(Box::new(e.clone())), &ty)
                        }
                        _ => false,
                    };
                    if !fits {
                        return Err(Outcome::Fault(Fault::ArrayTypeMismatch));
                    }
                }
                let Val::Ref(at) = array else {
                    return Err(FAULT_INTERNAL);
                };
                let Some(Obj::Array(_, items)) = self.heap.get_mut(at) else {
                    return Err(FAULT_INTERNAL);
                };
                let slot = usize::try_from(index)
                    .ok()
                    .and_then(|i| items.get_mut(i))
                    .ok_or(Outcome::Fault(Fault::IndexOutOfRange))?;
                *slot = narrow(&ty, value);
            }
            Op::StIndI4 => {
                let value = self.pop()?;
                let address = self.pop()?;
                self.store(address, value)?;
            }
            Op::LdSFld(f) => {
                let v = self.statics[*f];
                self.push(v)?;
            }
            Op::StSFld(f) => {
                let v = self.pop()?;
                self.statics[*f] = narrow(&module.fields[*f], v);
            }
        }
        Ok(())
    }

    fn store(&mut self, address: Val, value: Val) -> Step<()> {
        let Val::Ptr { frame, slot } = address else {
            return Err(FAULT_INTERNAL);
        };
        let local = self
            .frames
            .get_mut(frame)
            .and_then(|f| f.locals.get_mut(slot));
        *local.ok_or(FAULT_INTERNAL)? = value;
        Ok(())
    }

    // ── library shims ───────────────────────────────────────────────────────

    fn write(&mut self, to_stderr: bool, bytes: &[u8]) -> Step<()> {
        self.charge(bytes.len())?;
        if to_stderr {
            self.host.stderr.write(bytes);
        } else {
            self.host.stdout.write(bytes);
        }
        Ok(())
    }

    fn peek_byte(&mut self) -> Option<u8> {
        if self.pushed.is_none() {
            self.pushed = self.host.stdin.read_byte();
        }
        self.pushed
    }

    fn read_byte(&mut self) -> Option<u8> {
        self.pushed.take().or_else(|| self.host.stdin.read_byte())
    }

    /// The char a byte decodes to. Under Latin-1 each byte is its own char;
    /// the default (UTF-8) decoder is modelled for ASCII only.
    fn input_char(&self, byte: u8) -> Step<u16> {
        if byte < 0x80 || self.latin1_input {
            Ok(u16::from(byte))
        } else {
            Err(Outcome::Unmodelled(
                "non-ASCII input with the default console encoding",
            ))
        }
    }

    /// `Console.ReadLine`: up to `\n`, `\r` or `\r\n`; `None` at end of input.
    fn read_line(&mut self) -> Step<Option<Vec<u16>>> {
        let mut line = Vec::new();
        loop {
            match self.read_byte() {
                None => return Ok((!line.is_empty()).then_some(line)),
                Some(b'\n') => return Ok(Some(line)),
                Some(b'\r') => {
                    if self.peek_byte() == Some(b'\n') {
                        self.read_byte();
                    }
                    return Ok(Some(line));
                }
                Some(b) => {
                    let c = self.input_char(b)?;
                    self.charge(2)?;
                    line.push(c);
                }
            }
        }
    }

    /// `[start, start + count)` of `len`, or `ArgumentOutOfRangeException`.
    fn range(start: i32, count: i32, len: usize) -> Step<std::ops::Range<usize>> {
        let bad = Outcome::Fault(Fault::ArgumentOutOfRange);
        let start = usize::try_from(start).map_err(|_| bad.clone())?;
        let count = usize::try_from(count).map_err(|_| bad.clone())?;
        match start.checked_add(count) {
            Some(end) if end <= len => Ok(start..end),
            _ => Err(bad),
        }
    }

    fn float(&mut self) -> Step<f64> {
        match self.pop()? {
            // A single widens to the `float64` parameter.
            Val::F(x) | Val::R4(x) => Ok(x),
            _ => Err(FAULT_INTERNAL),
        }
    }

    fn math(&mut self, f: fn(f64) -> f64) -> Step<()> {
        let x = self.float()?;
        let r = f(x);
        self.push(Val::F(float_result(x, x, r)))
    }

    fn shim(&mut self, shim: Shim) -> Step<()> {
        match shim {
            Shim::ConsoleGetOut => self.new_object(Obj::Writer(false))?,
            Shim::ConsoleGetError => self.new_object(Obj::Writer(true))?,
            Shim::ConsoleGetIn => self.new_object(Obj::Reader)?,
            Shim::ConsoleOpenStdout => self.new_object(Obj::Stream)?,
            Shim::InvariantCulture => self.new_object(Obj::Culture)?,
            Shim::Latin1 => self.new_object(Obj::Latin1)?,
            Shim::ConsoleSetInputEncoding => {
                let v = self.pop()?;
                match self.object(v)? {
                    Obj::Latin1 => self.latin1_input = true,
                    _ => return Err(Outcome::Unmodelled("an input encoding other than Latin-1")),
                }
            }
            // Decimal; `WriteLine` adds the newline of the pinned host, `\n`.
            Shim::ConsoleWriteI64 | Shim::ConsoleWriteLineI32 | Shim::ConsoleWriteLineI64 => {
                let mut text = match self.pop()? {
                    Val::I4(n) => n.to_string(),
                    Val::I8(n) => n.to_string(),
                    _ => return Err(FAULT_INTERNAL),
                };
                if shim != Shim::ConsoleWriteI64 {
                    text.push('\n');
                }
                self.write(false, text.as_bytes())?;
            }
            Shim::WriterWriteString | Shim::WriterWriteI32 => {
                let value = self.pop()?;
                let writer = self.pop()?;
                let to_stderr = match self.object(writer)? {
                    Obj::Writer(e) => *e,
                    _ => return Err(FAULT_INTERNAL),
                };
                let text = match value {
                    Val::I4(n) => n.to_string(),
                    // The console encodes UTF-8; a lone surrogate is U+FFFD.
                    other => String::from_utf16_lossy(&self.units_or_empty(other)?),
                };
                self.write(to_stderr, text.as_bytes())?;
            }
            // Every write goes straight to the sink, so a flush has no effect.
            Shim::WriterFlush | Shim::StreamFlush => {
                let v = self.pop()?;
                self.object(v)?;
            }
            Shim::StreamWrite => {
                let count = self.pop_i4()?;
                let offset = self.pop_i4()?;
                let array = self.pop()?;
                let stream = self.pop()?;
                self.object(stream)?;
                let bytes = match self.object(array)? {
                    Obj::Array(Ty::UInt8, items) => {
                        Self::range(offset, count, items.len()).map(|r| {
                            items[r]
                                .iter()
                                .map(|v| if let Val::I4(n) = v { *n as u8 } else { 0 })
                                .collect::<Vec<u8>>()
                        })?
                    }
                    _ => return Err(FAULT_INTERNAL),
                };
                self.write(false, &bytes)?;
            }
            Shim::ConsoleRead => {
                let n = match self.read_byte() {
                    Some(b) => i32::from(self.input_char(b)?),
                    None => -1,
                };
                self.push(Val::I4(n))?;
            }
            Shim::ReaderPeek => {
                let v = self.pop()?;
                self.object(v)?;
                let n = match self.peek_byte() {
                    Some(b) => i32::from(self.input_char(b)?),
                    None => -1,
                };
                self.push(Val::I4(n))?;
            }
            Shim::ConsoleReadLine => {
                let v = match self.read_line()? {
                    Some(line) => self.text(line)?,
                    None => Val::Null,
                };
                self.push(v)?;
            }
            Shim::StringLength => {
                let v = self.pop()?;
                let n = self.units(v)?.len();
                self.push(Val::I4(i32::try_from(n).map_err(|_| FAULT_INTERNAL)?))?;
            }
            Shim::StringChars => {
                let index = self.pop_i4()?;
                let v = self.pop()?;
                let s = self.units(v)?;
                let c = usize::try_from(index)
                    .ok()
                    .and_then(|i| s.get(i))
                    .ok_or(Outcome::Fault(Fault::IndexOutOfRange))?;
                self.push(Val::I4(i32::from(*c)))?;
            }
            Shim::StringSubstring1 => {
                let start = self.pop_i4()?;
                let v = self.pop()?;
                let s = self.units(v)?;
                let rest = i32::try_from(s.len())
                    .map_err(|_| FAULT_INTERNAL)?
                    .saturating_sub(start);
                let r = Self::range(start, rest, s.len())?;
                let v = self.text(s[r].to_vec())?;
                self.push(v)?;
            }
            Shim::StringSubstring2 | Shim::StringRemove => {
                let count = self.pop_i4()?;
                let start = self.pop_i4()?;
                let v = self.pop()?;
                let mut s = self.units(v)?.to_vec();
                let r = Self::range(start, count, s.len())?;
                if shim == Shim::StringRemove {
                    s.drain(r);
                } else {
                    s = s[r].to_vec();
                }
                let v = self.text(s)?;
                self.push(v)?;
            }
            Shim::StringIndexOf => {
                let c = self.pop_i4()?;
                let v = self.pop()?;
                let at = self.units(v)?.iter().position(|&u| i32::from(u) == c);
                self.push(Val::I4(at.map_or(-1, |i| i as i32)))?;
            }
            Shim::StringTrimStart | Shim::StringTrimEnd => {
                let c = self.pop_i4()?;
                let v = self.pop()?;
                let s = self.units(v)?;
                let keep = |u: &u16| i32::from(*u) != c;
                let r = if shim == Shim::StringTrimStart {
                    s.iter().position(keep).unwrap_or(s.len())..s.len()
                } else {
                    0..s.iter().rposition(keep).map_or(0, |i| i + 1)
                };
                let v = self.text(s[r].to_vec())?;
                self.push(v)?;
            }
            Shim::StringConcat => {
                let b = self.pop()?;
                let a = self.pop()?;
                let mut s = self.units_or_empty(a)?.to_vec();
                let t = self.units_or_empty(b)?;
                self.charge(t.len().saturating_mul(2))?;
                s.extend_from_slice(&t);
                let v = self.text(s)?;
                self.push(v)?;
            }
            Shim::StringEquals => {
                let b = self.pop()?;
                let a = self.pop()?;
                let same = match (a, b) {
                    (Val::Null, Val::Null) => true,
                    (Val::Null, _) | (_, Val::Null) => false,
                    _ => self.units(a)? == self.units(b)?,
                };
                self.push(Val::I4(same.into()))?;
            }
            // Only the sign is documented; `ordinal_difference` gives the value
            // .NET 9 returns. Null sorts before every string (-1 or 1).
            Shim::StringCompareOrdinal => {
                let b = self.pop()?;
                let a = self.pop()?;
                let n = match (a, b) {
                    (Val::Null, Val::Null) => 0,
                    (Val::Null, _) => -1,
                    (_, Val::Null) => 1,
                    _ => ordinal_difference(&self.units(a)?, &self.units(b)?),
                };
                self.push(Val::I4(n))?;
            }
            Shim::CharToString => {
                let c = self.pop_i4()?;
                let v = self.text(vec![c as u16])?;
                self.push(v)?;
            }
            Shim::DoubleToString => {
                let culture = self.pop()?;
                let format = self.pop()?;
                let address = self.pop()?;
                if !matches!(self.object(culture)?, Obj::Culture)
                    || *self.units(format)? != [u16::from(b'R')]
                {
                    return Err(Outcome::Unmodelled(
                        "a Double.ToString format other than invariant \"R\"",
                    ));
                }
                let Val::Ptr { frame, slot } = address else {
                    return Err(FAULT_INTERNAL);
                };
                let value = self
                    .frames
                    .get(frame)
                    .and_then(|f| f.locals.get(slot))
                    .copied();
                let Some(Val::F(x)) = value else {
                    return Err(FAULT_INTERNAL);
                };
                let v = self.text(dotnet_round_trip(x).encode_utf16().collect())?;
                self.push(v)?;
            }
            Shim::Int32Parse | Shim::Int64Parse => {
                self.pop()?;
                let v = self.pop()?;
                // `Parse(null)` is `ArgumentNullException`, not a null
                // dereference.
                if v == Val::Null {
                    return Err(Outcome::Fault(Fault::ArgumentNull));
                }
                let n = match parse_integer(&self.units(v)?) {
                    Parsed::Value(n) => n,
                    Parsed::Format => return Err(Outcome::Fault(Fault::Format)),
                    Parsed::Overflow => return Err(Outcome::Fault(Fault::Overflow)),
                };
                let overflow = |_| Outcome::Fault(Fault::Overflow);
                let v = if shim == Shim::Int32Parse {
                    Val::I4(i32::try_from(n).map_err(overflow)?)
                } else {
                    Val::I8(i64::try_from(n).map_err(overflow)?)
                };
                self.push(v)?;
            }
            // Null or unreadable input stores 0 and returns false.
            Shim::Int32TryParse | Shim::Int64TryParse => {
                let address = self.pop()?;
                let v = self.pop()?;
                let n = if v == Val::Null {
                    None
                } else {
                    match parse_integer(&self.units(v)?) {
                        Parsed::Value(n) => Some(n),
                        Parsed::Format | Parsed::Overflow => None,
                    }
                };
                let (value, ok) = if shim == Shim::Int32TryParse {
                    let n = n.and_then(|n| i32::try_from(n).ok());
                    (Val::I4(n.unwrap_or(0)), n.is_some())
                } else {
                    let n = n.and_then(|n| i64::try_from(n).ok());
                    (Val::I8(n.unwrap_or(0)), n.is_some())
                };
                self.store(address, value)?;
                self.push(Val::I4(ok.into()))?;
            }
            Shim::DoubleToBits => {
                let x = self.float()?;
                self.push(Val::I8(x.to_bits() as i64))?;
            }
            Shim::MathSign => {
                let n = self.pop_i4()?;
                self.push(Val::I4(n.signum()))?;
            }
            Shim::MathFloor => self.math(f64::floor)?,
            Shim::MathAbs => self.math(f64::abs)?,
            Shim::MathSqrt => self.math(f64::sqrt)?,
            Shim::MathSin => self.math(f64::sin)?,
            Shim::MathCos => self.math(f64::cos)?,
            Shim::MathTan => self.math(f64::tan)?,
            Shim::MathAtan => self.math(f64::atan)?,
            Shim::MathLog => self.math(f64::ln)?,
            Shim::MathExp => self.math(f64::exp)?,
            Shim::MathPow => {
                let b = self.float()?;
                let a = self.float()?;
                self.push(Val::F(float_result(a, b, a.powf(b))))?;
            }
        }
        Ok(())
    }

    fn new_object(&mut self, obj: Obj) -> Step<()> {
        let v = self.alloc(obj)?;
        self.push(v)
    }
}
