//! The interpreter. It only ever sees verified code (JVMS §2.5, §6.5).
//!
//! ```text
//!   frame: method, pc, locals [..max_locals], stack [..max_stack]
//!   heap : strings, arrays, boxed ints, exceptions, the two streams
//! ```
//!
//! A `long` or `double` is one [`Value`] followed by [`Value::Second`], so that
//! `dup2`, `swap` and local numbering work on words exactly as the spec says.
//!
//! The machine keeps its own frame stack (no Rust recursion), and every run is
//! bounded in steps, bytes and frames (LANG110 SM18). There is no collector: a
//! program that allocates past the ceiling ends with [`LimitKind::Memory`].

use crate::decode::{BinOp, Callee, Class, Cond, Elem, FieldTarget, Insn, Invoke, Kind, Method};
use crate::shims::Shim;
use crate::types::{self, Type};
use std::rc::Rc;

/// Where the program's standard input comes from.
pub trait ByteInput {
    /// The next byte, or `None` at end of input.
    fn read_byte(&mut self) -> std::io::Result<Option<u8>>;
}

impl ByteInput for &[u8] {
    fn read_byte(&mut self) -> std::io::Result<Option<u8>> {
        Ok(self.split_first().map(|(first, rest)| {
            *self = rest;
            *first
        }))
    }
}

/// Where the program's output goes.
pub trait ByteOutput {
    fn write_bytes(&mut self, bytes: &[u8]) -> std::io::Result<()>;
}

impl ByteOutput for Vec<u8> {
    fn write_bytes(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

/// The three streams. The machine has no other way to reach the outside.
pub struct Host<'a> {
    pub stdin: &'a mut dyn ByteInput,
    pub stdout: &'a mut dyn ByteOutput,
    pub stderr: &'a mut dyn ByteOutput,
}

/// The budgets of one run. There is no default.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub steps: u64,
    /// Bytes of heap and frames, approximately.
    pub memory: usize,
    pub frames: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    Steps,
    Memory,
    Frames,
}

/// A word of a local or of the operand stack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Null,
    /// A handle into the run's heap.
    Ref(usize),
    /// The second word of a `long` or `double`.
    Second,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The named stream failed.
    Io,
    /// A request the shim table does not model, found only at run time.
    Unmodelled(&'static str),
    /// The entry method or its arguments do not exist.
    NoEntry,
    /// A verified program reached a state verification rules out: a machine bug.
    Internal,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The entry method returned (`None` for `void`).
    Returned(Option<Value>),
    /// An exception nobody caught. `message` is `None` for platform exceptions.
    Threw { class: String, message: Option<String> },
    Limit(LimitKind),
    Fault(Fault),
}

/// The outcome, and where the run stopped.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub outcome: Outcome,
    pub method: String,
    pub offset: usize,
    pub steps: u64,
}

enum Obj {
    Str(Rc<[u16]>),
    Bytes(Vec<i8>),
    Ints(Vec<i32>),
    Floats(Vec<f32>),
    Longs(Vec<i64>),
    Doubles(Vec<f64>),
    Refs { class: Rc<str>, element: Rc<str>, items: Vec<Value> },
    Boxed(i32),
    /// An object between `new` and `<init>`, or a thrown exception.
    Exception { class: Rc<str>, message: Option<Rc<[u16]>> },
    Out,
    Err,
}

/// Something that stops the current instruction.
enum Stop {
    Throw(Value),
    End(Outcome),
}

type Step<T = ()> = Result<T, Stop>;

fn internal<T>() -> Step<T> {
    Err(Stop::End(Outcome::Fault(Fault::Internal)))
}

struct Frame<'c> {
    method: &'c Method,
    pc: usize,
    locals: Vec<Value>,
    stack: Vec<Value>,
}

impl Frame<'_> {
    fn pop(&mut self) -> Step<Value> {
        self.stack.pop().map_or_else(internal, Ok)
    }
    fn int(&mut self) -> Step<i32> {
        match self.pop()? {
            Value::Int(v) => Ok(v),
            _ => internal(),
        }
    }
    fn float(&mut self) -> Step<f32> {
        match self.pop()? {
            Value::Float(v) => Ok(v),
            _ => internal(),
        }
    }
    fn long(&mut self) -> Step<i64> {
        match (self.pop()?, self.pop()?) {
            (Value::Second, Value::Long(v)) => Ok(v),
            _ => internal(),
        }
    }
    fn double(&mut self) -> Step<f64> {
        match (self.pop()?, self.pop()?) {
            (Value::Second, Value::Double(v)) => Ok(v),
            _ => internal(),
        }
    }
    fn push(&mut self, v: Value) {
        self.stack.push(v);
        if matches!(v, Value::Long(_) | Value::Double(_)) {
            self.stack.push(Value::Second);
        }
    }
    /// Pop one argument of type `t` (one or two words).
    fn argument(&mut self, t: &Type) -> Step<Value> {
        let top = self.pop()?;
        if t.words() == 2 {
            self.pop()
        } else {
            Ok(top)
        }
    }
    fn arguments(&mut self, params: &[Type]) -> Step<Vec<Value>> {
        let mut out = Vec::with_capacity(params.len());
        for p in params.iter().rev() {
            out.push(self.argument(p)?);
        }
        out.reverse();
        Ok(out)
    }
}

struct Machine<'c, 'h> {
    class: &'c Class,
    host: Host<'h>,
    heap: Vec<Obj>,
    fields: Vec<Value>,
    /// The two streams and the tape are made on first use.
    out: Option<Value>,
    err: Option<Value>,
    tape: Option<Value>,
    memory: usize,
    /// Steps left: one per instruction, plus the other work an instruction
    /// causes (handler scans, long strings, large frames).
    steps: u64,
}

fn zero(t: &Type) -> Value {
    match t {
        Type::Int(_) => Value::Int(0),
        Type::Float => Value::Float(0.0),
        Type::Long => Value::Long(0),
        Type::Double => Value::Double(0.0),
        Type::Ref(_) => Value::Null,
    }
}

fn units(text: &str) -> Rc<[u16]> {
    text.encode_utf16().collect::<Vec<_>>().into()
}

impl Machine<'_, '_> {
    fn charge(&mut self, bytes: usize) -> Step {
        self.memory = self.memory.checked_sub(bytes).map_or_else(|| Err(Stop::End(Outcome::Limit(LimitKind::Memory))), Ok)?;
        Ok(())
    }

    fn work(&mut self, steps: usize) -> Step {
        let left = self.steps.checked_sub(steps as u64);
        self.steps = left.map_or_else(|| Err(Stop::End(Outcome::Limit(LimitKind::Steps))), Ok)?;
        Ok(())
    }

    fn alloc(&mut self, obj: Obj, bytes: usize) -> Step<Value> {
        self.charge(bytes.saturating_add(32))?;
        self.heap.push(obj);
        Ok(Value::Ref(self.heap.len() - 1))
    }

    /// Throw a platform exception (never a LANG83 trap kind).
    fn throw<T>(&mut self, class: &str) -> Step<T> {
        let v = self.alloc(Obj::Exception { class: class.into(), message: None }, 16)?;
        Err(Stop::Throw(v))
    }

    fn object(&mut self, v: Value) -> Step<usize> {
        match v {
            Value::Ref(i) if i < self.heap.len() => Ok(i),
            Value::Null => self.throw("java/lang/NullPointerException"),
            _ => internal(),
        }
    }

    fn string(&mut self, v: Value) -> Step<Rc<[u16]>> {
        let i = self.object(v)?;
        match &self.heap[i] {
            Obj::Str(s) => Ok(s.clone()),
            _ => internal(),
        }
    }

    fn new_string(&mut self, s: Rc<[u16]>) -> Step<Value> {
        let bytes = s.len() * 2;
        self.alloc(Obj::Str(s), bytes)
    }

    /// The runtime class of an object, for `checkcast`, `instanceof`,
    /// `aastore` and exception handlers.
    fn class_of(&self, i: usize) -> &str {
        match &self.heap[i] {
            Obj::Str(_) => types::STRING,
            Obj::Bytes(_) => "[B",
            Obj::Ints(_) => "[I",
            Obj::Floats(_) => "[F",
            Obj::Longs(_) => "[J",
            Obj::Doubles(_) => "[D",
            Obj::Refs { class, .. } | Obj::Exception { class, .. } => class,
            Obj::Boxed(_) => types::INTEGER,
            Obj::Out | Obj::Err => types::PRINT_STREAM,
        }
    }

    fn is_instance(&mut self, i: usize, class: &str) -> Step<bool> {
        // A platform exception class with no row is only ever "not a subtype"
        // of the classes we model, except of `Throwable` and `Object`.
        match types::assignable(self.class_of(i), class, &self.class.name) {
            Some(answer) => Ok(answer),
            None => Err(Stop::End(Outcome::Fault(Fault::Unmodelled("subtype of an unlisted class")))),
        }
    }

    /// Write program output. The host keeps it, so it is charged like heap.
    fn write(&mut self, to_err: bool, bytes: &[u8]) -> Step {
        self.charge(bytes.len())?;
        let stream = if to_err { &mut self.host.stderr } else { &mut self.host.stdout };
        stream.write_bytes(bytes).map_err(|_| Stop::End(Outcome::Fault(Fault::Io)))
    }

    fn static_field(&mut self, shim: Shim) -> Step<Value> {
        let (made, obj, bytes) = match shim {
            Shim::SystemOut => (self.out, Obj::Out, 0),
            Shim::SystemErr => (self.err, Obj::Err, 0),
            Shim::Tape => match self.tape {
                Some(v) => return Ok(v),
                None => (None, Obj::Bytes(vec![0; 30_000]), 30_000),
            },
            _ => return internal(),
        };
        if let Some(v) = made {
            return Ok(v);
        }
        let v = self.alloc(obj, bytes)?;
        match shim {
            Shim::SystemOut => self.out = Some(v),
            Shim::SystemErr => self.err = Some(v),
            _ => self.tape = Some(v),
        }
        Ok(v)
    }

    /// Is the receiver `System.err`?
    fn stream(&mut self, v: Value) -> Step<bool> {
        let i = self.object(v)?;
        match self.heap[i] {
            Obj::Out => Ok(false),
            Obj::Err => Ok(true),
            _ => internal(),
        }
    }

    fn shim(&mut self, shim: Shim, this: Option<Value>, args: &[Value]) -> Step<Option<Value>> {
        use Value as V;
        let this_value = this.unwrap_or(V::Null);
        Ok(match (shim, args) {
            (Shim::PrintLong, [V::Long(v)]) => {
                let err = self.stream(this_value)?;
                self.write(err, v.to_string().as_bytes())?;
                None
            }
            (Shim::Println, [V::Long(v)]) => {
                self.write(false, format!("{v}\n").as_bytes())?;
                None
            }
            (Shim::Write, [array, V::Int(offset), V::Int(length)]) => {
                let err = self.stream(this_value)?;
                let i = self.object(*array)?;
                let Obj::Bytes(data) = &self.heap[i] else { return internal() };
                let range = usize::try_from(*offset).ok().zip(usize::try_from(*length).ok());
                match range.and_then(|(o, l)| data.get(o..o.checked_add(l)?)) {
                    Some(slice) => {
                        let bytes: Vec<u8> = slice.iter().map(|b| *b as u8).collect();
                        self.write(err, &bytes)?;
                        None
                    }
                    None => return self.throw("java/lang/IndexOutOfBoundsException"),
                }
            }
            (Shim::Flush, []) => {
                self.stream(this_value)?;
                None
            }
            (Shim::Putchar, [V::Int(c)]) => {
                self.write(false, &[*c as u8])?;
                None
            }
            (Shim::Getchar, []) => {
                // The helper returns 0 both at end of input and on an error.
                Some(V::Int(self.host.stdin.read_byte().ok().flatten().map_or(0, i32::from)))
            }
            (Shim::Charat, [V::Int(index)]) => {
                let s = self.string(this_value)?;
                match usize::try_from(*index).ok().and_then(|i| s.get(i)) {
                    Some(unit) => Some(V::Int(i32::from(*unit))),
                    None => return self.throw("java/lang/StringIndexOutOfBoundsException"),
                }
            }
            (Shim::CompareTo, [other]) => {
                let (a, b) = (self.string(this_value)?, self.string(*other)?);
                self.work(a.len().min(b.len()) / 64)?;
                let differing = a.iter().zip(b.iter()).find(|(x, y)| x != y);
                Some(V::Int(match differing {
                    Some((x, y)) => i32::from(*x) - i32::from(*y),
                    None => a.len() as i32 - b.len() as i32,
                }))
            }
            (Shim::Concat, [other]) => {
                let (a, b) = (self.string(this_value)?, self.string(*other)?);
                let joined: Vec<u16> = a.iter().chain(b.iter()).copied().collect();
                Some(self.new_string(joined.into())?)
            }
            (Shim::Equals, [other]) => {
                let a = self.string(this_value)?;
                self.work(a.len() / 64)?;
                let equal = match other {
                    V::Ref(i) => matches!(self.heap.get(*i), Some(Obj::Str(b)) if *b == a),
                    _ => false,
                };
                Some(V::Int(i32::from(equal)))
            }
            (Shim::GetBytes, [charset]) => {
                let s = self.string(this_value)?;
                if self.string(*charset)? != units("ISO-8859-1") {
                    return Err(Stop::End(Outcome::Fault(Fault::Unmodelled("getBytes charset"))));
                }
                // The encoder writes one '?' per unmappable character, and a
                // surrogate pair is one character.
                let bytes: Vec<i8> = char::decode_utf16(s.iter().copied())
                    .map(|c| c.ok().and_then(|c| u8::try_from(u32::from(c)).ok()).unwrap_or(b'?') as i8)
                    .collect();
                let length = bytes.len();
                Some(self.alloc(Obj::Bytes(bytes), length)?)
            }
            (Shim::Length, []) => Some(V::Int(self.string(this_value)?.len() as i32)),
            (Shim::Substring, [V::Int(begin), V::Int(end)]) => {
                let s = self.string(this_value)?;
                let range = usize::try_from(*begin).ok().zip(usize::try_from(*end).ok());
                match range.and_then(|(b, e)| s.get(b..e)) {
                    Some(part) => Some(self.new_string(part.into())?),
                    None => return self.throw("java/lang/StringIndexOutOfBoundsException"),
                }
            }
            (Shim::IntegerSignum, [V::Int(v)]) => Some(V::Int(v.signum())),
            (Shim::IntegerValueOf, [V::Int(v)]) => Some(self.alloc(Obj::Boxed(*v), 4)?),
            (Shim::IntValue, []) => {
                let i = self.object(this_value)?;
                let Obj::Boxed(v) = self.heap[i] else { return internal() };
                Some(V::Int(v))
            }
            (Shim::Abs, [V::Double(v)]) => Some(V::Double(v.abs())),
            (Shim::Floor, [V::Double(v)]) => Some(V::Double(v.floor())),
            (Shim::Sqrt, [V::Double(v)]) => Some(V::Double(v.sqrt())),
            (Shim::FloorDiv, [V::Long(a), V::Long(b)]) => {
                if *b == 0 {
                    return self.throw("java/lang/ArithmeticException");
                }
                let q = a.wrapping_div(*b);
                let down = a.wrapping_rem(*b) != 0 && (*a < 0) != (*b < 0);
                Some(V::Long(if down { q.wrapping_sub(1) } else { q }))
            }
            (Shim::FloorMod, [V::Long(a), V::Long(b)]) => {
                if *b == 0 {
                    return self.throw("java/lang/ArithmeticException");
                }
                let r = a.wrapping_rem(*b);
                Some(V::Long(if r != 0 && (r < 0) != (*b < 0) { r.wrapping_add(*b) } else { r }))
            }
            (Shim::RawLongBits, [V::Double(v)]) => Some(V::Long(v.to_bits() as i64)),
            (Shim::ExceptionInit, [message]) => {
                let text = match message {
                    V::Null => None,
                    other => Some(self.string(*other)?),
                };
                let i = self.object(this_value)?;
                let Obj::Exception { message, .. } = &mut self.heap[i] else { return internal() };
                *message = text;
                None
            }
            _ => return internal(),
        })
    }

    fn array_load(&mut self, elem: Elem, array: Value, index: i32) -> Step<Value> {
        let i = self.object(array)?;
        let at = usize::try_from(index).ok();
        let found = match (&self.heap[i], elem) {
            (Obj::Bytes(a), Elem::Byte) => at.and_then(|k| a.get(k)).map(|v| Value::Int(i32::from(*v))),
            (Obj::Ints(a), Elem::Int) => at.and_then(|k| a.get(k)).map(|v| Value::Int(*v)),
            (Obj::Floats(a), Elem::Float) => at.and_then(|k| a.get(k)).map(|v| Value::Float(*v)),
            (Obj::Longs(a), Elem::Long) => at.and_then(|k| a.get(k)).map(|v| Value::Long(*v)),
            (Obj::Doubles(a), Elem::Double) => at.and_then(|k| a.get(k)).map(|v| Value::Double(*v)),
            (Obj::Refs { items, .. }, Elem::Ref) => at.and_then(|k| items.get(k)).copied(),
            _ => return internal(),
        };
        found.map_or_else(|| self.throw("java/lang/ArrayIndexOutOfBoundsException"), Ok)
    }

    fn array_store(&mut self, array: Value, index: i32, value: Value) -> Step {
        let i = self.object(array)?;
        // A reference array accepts only instances of its element class.
        if let (Obj::Refs { element, items, .. }, Value::Ref(v)) = (&self.heap[i], value) {
            let element = element.clone();
            let in_bounds = usize::try_from(index).ok().is_some_and(|k| k < items.len());
            if in_bounds && !self.is_instance(v, &element)? {
                return self.throw("java/lang/ArrayStoreException");
            }
        }
        let at = usize::try_from(index).ok();
        let stored = match (&mut self.heap[i], value) {
            (Obj::Bytes(a), Value::Int(v)) => at.and_then(|k| a.get_mut(k)).map(|s| *s = v as i8),
            (Obj::Ints(a), Value::Int(v)) => at.and_then(|k| a.get_mut(k)).map(|s| *s = v),
            (Obj::Floats(a), Value::Float(v)) => at.and_then(|k| a.get_mut(k)).map(|s| *s = v),
            (Obj::Longs(a), Value::Long(v)) => at.and_then(|k| a.get_mut(k)).map(|s| *s = v),
            (Obj::Doubles(a), Value::Double(v)) => at.and_then(|k| a.get_mut(k)).map(|s| *s = v),
            (Obj::Refs { items, .. }, v @ (Value::Ref(_) | Value::Null)) => at.and_then(|k| items.get_mut(k)).map(|s| *s = v),
            _ => return internal(),
        };
        stored.map_or_else(|| self.throw("java/lang/ArrayIndexOutOfBoundsException"), Ok)
    }

    fn new_array(&mut self, class: &Rc<str>, element: Option<&Rc<str>>, length: i32) -> Step<Value> {
        let Ok(n) = usize::try_from(length) else {
            return self.throw("java/lang/NegativeArraySizeException");
        };
        let width = match &**class {
            "[B" => 1,
            "[I" | "[F" => 4,
            "[J" | "[D" => 8,
            _ => std::mem::size_of::<Value>(),
        };
        // Charge before allocating, so a huge length cannot exhaust the host.
        self.charge(n.saturating_mul(width))?;
        let obj = match &**class {
            "[B" => Obj::Bytes(vec![0; n]),
            "[I" => Obj::Ints(vec![0; n]),
            "[F" => Obj::Floats(vec![0.0; n]),
            "[J" => Obj::Longs(vec![0; n]),
            "[D" => Obj::Doubles(vec![0.0; n]),
            _ => {
                let Some(element) = element else { return internal() };
                Obj::Refs { class: class.clone(), element: element.clone(), items: vec![Value::Null; n] }
            }
        };
        self.alloc(obj, 0)
    }

    /// Execute one non-call, non-return instruction.
    fn execute(&mut self, frame: &mut Frame<'_>, insn: &Insn) -> Step {
        use Value as V;
        match insn {
            Insn::Null => frame.push(V::Null),
            Insn::Int(v) => frame.push(V::Int(*v)),
            Insn::Long(v) => frame.push(V::Long(*v)),
            Insn::Float(v) => frame.push(V::Float(*v)),
            Insn::Double(v) => frame.push(V::Double(*v)),
            Insn::Str(s) => {
                let v = self.new_string(s.clone())?;
                frame.push(v);
            }
            Insn::Load(_, index) => match frame.locals.get(*index) {
                Some(v) => {
                    let v = *v;
                    frame.push(v);
                }
                None => return internal(),
            },
            Insn::Store(kind, index) => {
                let wide = matches!(kind, Kind::Long | Kind::Double);
                if wide {
                    frame.pop()?;
                }
                let v = frame.pop()?;
                match frame.locals.get_mut(*index..*index + 1 + usize::from(wide)) {
                    Some(slots) => {
                        slots[0] = v;
                        if wide {
                            slots[1] = V::Second;
                        }
                    }
                    None => return internal(),
                }
            }
            Insn::ALoad(elem) => {
                let index = frame.int()?;
                let array = frame.pop()?;
                let v = self.array_load(*elem, array, index)?;
                frame.push(v);
            }
            Insn::AStore(elem) => {
                let value = match elem {
                    Elem::Long => V::Long(frame.long()?),
                    Elem::Double => V::Double(frame.double()?),
                    _ => frame.pop()?,
                };
                let index = frame.int()?;
                let array = frame.pop()?;
                self.array_store(array, index, value)?;
            }
            Insn::Dup => {
                let v = frame.pop()?;
                frame.stack.extend([v, v]);
            }
            Insn::Dup2 => {
                let (b, a) = (frame.pop()?, frame.pop()?);
                frame.stack.extend([a, b, a, b]);
            }
            Insn::Swap => {
                let (b, a) = (frame.pop()?, frame.pop()?);
                frame.stack.extend([b, a]);
            }
            Insn::Bin(kind, op) => self.binary(frame, *kind, *op)?,
            Insn::Neg(kind) => {
                let v = match kind {
                    Kind::Int => V::Int(frame.int()?.wrapping_neg()),
                    Kind::Long => V::Long(frame.long()?.wrapping_neg()),
                    Kind::Float => V::Float(-frame.float()?),
                    Kind::Double => V::Double(-frame.double()?),
                    Kind::Ref => return internal(),
                };
                frame.push(v);
            }
            Insn::Convert(from, to) => {
                // Rust's float-to-int `as` saturates and maps NaN to 0, which
                // is exactly d2i and d2l (§2.8.3).
                let v = match (from, to) {
                    (Kind::Int, Kind::Long) => V::Long(i64::from(frame.int()?)),
                    (Kind::Int, Kind::Double) => V::Double(f64::from(frame.int()?)),
                    (Kind::Long, Kind::Int) => V::Int(frame.long()? as i32),
                    (Kind::Long, Kind::Double) => V::Double(frame.long()? as f64),
                    (Kind::Double, Kind::Int) => V::Int(frame.double()? as i32),
                    (Kind::Double, Kind::Long) => V::Long(frame.double()? as i64),
                    _ => return internal(),
                };
                frame.push(v);
            }
            Insn::Lcmp => {
                let (b, a) = (frame.long()?, frame.long()?);
                frame.push(V::Int(a.cmp(&b) as i32));
            }
            Insn::Dcmp(nan) => {
                let (b, a) = (frame.double()?, frame.double()?);
                frame.push(V::Int(a.partial_cmp(&b).map_or(*nan, |o| o as i32)));
            }
            Insn::GetStatic(target, _) => {
                let v = match target {
                    FieldTarget::Module(i) => *self.fields.get(*i).map_or_else(internal, Ok)?,
                    FieldTarget::Shim(shim) => self.static_field(*shim)?,
                };
                frame.push(v);
            }
            Insn::PutStatic(FieldTarget::Module(i), ty) => {
                let v = frame.argument(ty)?;
                *self.fields.get_mut(*i).map_or_else(internal, Ok)? = v;
            }
            Insn::New(class) => {
                let v = self.alloc(Obj::Exception { class: class.clone(), message: None }, 16)?;
                frame.push(v);
            }
            Insn::NewArray(class, element) => {
                let length = frame.int()?;
                let v = self.new_array(class, element.as_ref(), length)?;
                frame.push(v);
            }
            Insn::ArrayLength => {
                let array = frame.pop()?;
                let i = self.object(array)?;
                let n = match &self.heap[i] {
                    Obj::Bytes(a) => a.len(),
                    Obj::Ints(a) => a.len(),
                    Obj::Floats(a) => a.len(),
                    Obj::Longs(a) => a.len(),
                    Obj::Doubles(a) => a.len(),
                    Obj::Refs { items, .. } => items.len(),
                    _ => return internal(),
                };
                frame.push(V::Int(n as i32));
            }
            Insn::Athrow => {
                let v = frame.pop()?;
                self.object(v)?;
                return Err(Stop::Throw(v));
            }
            Insn::CheckCast(class) => {
                let v = frame.pop()?;
                if let V::Ref(i) = v {
                    if !self.is_instance(i, class)? {
                        return self.throw("java/lang/ClassCastException");
                    }
                }
                frame.push(v);
            }
            Insn::InstanceOf(class) => {
                let answer = match frame.pop()? {
                    V::Ref(i) => self.is_instance(i, class)?,
                    _ => false,
                };
                frame.push(V::Int(i32::from(answer)));
            }
            // Jumps, calls and returns are handled by the run loop.
            _ => return internal(),
        }
        Ok(())
    }

    fn binary(&mut self, frame: &mut Frame<'_>, kind: Kind, op: BinOp) -> Step {
        use BinOp as B;
        use Value as V;
        let v = match kind {
            Kind::Int => {
                let (b, a) = (frame.int()?, frame.int()?);
                if matches!(op, B::Div | B::Rem) && b == 0 {
                    return self.throw("java/lang/ArithmeticException");
                }
                V::Int(match op {
                    B::Add => a.wrapping_add(b),
                    B::Sub => a.wrapping_sub(b),
                    B::Mul => a.wrapping_mul(b),
                    B::Div => a.wrapping_div(b),
                    B::Rem => a.wrapping_rem(b),
                    B::And => a & b,
                    B::Or => a | b,
                    B::Xor => a ^ b,
                    // `wrapping_shl` masks the count to 5 bits, as §6.5 says.
                    B::Shl => a.wrapping_shl(b as u32),
                    B::Shr => a.wrapping_shr(b as u32),
                    B::Ushr => return internal(),
                })
            }
            Kind::Long => {
                // A shift count is an int.
                let b = if matches!(op, B::Shl | B::Shr | B::Ushr) { i64::from(frame.int()?) } else { frame.long()? };
                let a = frame.long()?;
                if matches!(op, B::Div | B::Rem) && b == 0 {
                    return self.throw("java/lang/ArithmeticException");
                }
                V::Long(match op {
                    B::Add => a.wrapping_add(b),
                    B::Sub => a.wrapping_sub(b),
                    B::Mul => a.wrapping_mul(b),
                    B::Div => a.wrapping_div(b),
                    B::Rem => a.wrapping_rem(b),
                    B::And => a & b,
                    B::Or => a | b,
                    B::Xor => a ^ b,
                    B::Shl => a.wrapping_shl(b as u32),
                    B::Shr => a.wrapping_shr(b as u32),
                    B::Ushr => (a as u64).wrapping_shr(b as u32) as i64,
                })
            }
            // IEEE 754; Rust's `%` is fmod, which is frem and drem (§6.5).
            Kind::Float => {
                let (b, a) = (frame.float()?, frame.float()?);
                V::Float(match op {
                    B::Add => a + b,
                    B::Sub => a - b,
                    B::Mul => a * b,
                    B::Div => a / b,
                    _ => return internal(),
                })
            }
            Kind::Double => {
                let (b, a) = (frame.double()?, frame.double()?);
                V::Double(match op {
                    B::Add => a + b,
                    B::Sub => a - b,
                    B::Mul => a * b,
                    B::Div => a / b,
                    _ => return internal(),
                })
            }
            Kind::Ref => return internal(),
        };
        frame.push(v);
        Ok(())
    }

    fn frame<'c>(&mut self, method: &'c Method, args: &[Value]) -> Step<Frame<'c>> {
        self.charge((method.max_locals + method.max_stack) * 16 + 64)?;
        // Frames are released, so zeroing them must cost steps too.
        self.work((method.max_locals + method.max_stack) / 64)?;
        let mut locals = Vec::with_capacity(method.max_locals);
        for v in args {
            locals.push(*v);
            if matches!(v, Value::Long(_) | Value::Double(_)) {
                locals.push(Value::Second);
            }
        }
        if locals.len() > method.max_locals {
            return internal();
        }
        locals.resize(method.max_locals, Value::Int(0));
        Ok(Frame { method, pc: 0, locals, stack: Vec::new() })
    }

    /// Give a popped frame's budget back: frames are not garbage.
    fn release(&mut self, method: &Method) {
        self.memory = self.memory.saturating_add((method.max_locals + method.max_stack) * 16 + 64);
    }

    /// Find the handler for `thrown`, popping frames until one has it.
    fn unwind(&mut self, frames: &mut Vec<Frame<'_>>, thrown: Value) -> Step {
        let Value::Ref(i) = thrown else { return internal() };
        while let Some(frame) = frames.last_mut() {
            // `pc` still names the instruction that threw (or the call).
            for c in &frame.method.catches {
                self.work(1)?;
                if (c.start..c.end).contains(&frame.pc) && (!c.typed || self.is_instance(i, &c.class)?) {
                    frame.stack.clear();
                    frame.stack.push(thrown);
                    frame.pc = c.target;
                    return Ok(());
                }
            }
            if frames.len() == 1 {
                break;
            }
            if let Some(done) = frames.pop() {
                self.release(done.method);
            }
        }
        let outcome = match &self.heap[i] {
            Obj::Exception { class, message } => Outcome::Threw {
                class: class.to_string(),
                message: message.as_ref().map(|m| String::from_utf16_lossy(m)),
            },
            _ => Outcome::Fault(Fault::Internal),
        };
        Err(Stop::End(outcome))
    }
}

fn holds(c: Cond, a: i32, b: i32) -> bool {
    match c {
        Cond::Eq => a == b,
        Cond::Ne => a != b,
        Cond::Lt => a < b,
        Cond::Ge => a >= b,
        Cond::Gt => a > b,
        Cond::Le => a <= b,
    }
}

impl<'c> Machine<'c, '_> {
    /// One instruction of the top frame. `Ok(Some(_))` ends the run.
    fn step(&mut self, frames: &mut Vec<Frame<'c>>, limit: usize) -> Step<Option<Option<Value>>> {
        let class = self.class;
        let Some(frame) = frames.last_mut() else { return internal() };
        let method = frame.method;
        let Some(insn) = method.code.get(frame.pc) else { return internal() };
        match insn {
            Insn::Goto(t) => {
                frame.pc = *t;
                return Ok(None);
            }
            Insn::If(c, t) => {
                let a = frame.int()?;
                frame.pc = if holds(*c, a, 0) { *t } else { frame.pc + 1 };
                return Ok(None);
            }
            Insn::IfIcmp(c, t) => {
                let (b, a) = (frame.int()?, frame.int()?);
                frame.pc = if holds(*c, a, b) { *t } else { frame.pc + 1 };
                return Ok(None);
            }
            Insn::IfNull(t) => {
                frame.pc = if frame.pop()? == Value::Null { *t } else { frame.pc + 1 };
                return Ok(None);
            }
            Insn::Return(_) => {
                let value = match &method.sig.ret {
                    Some(t) => Some(frame.argument(t)?),
                    None => None,
                };
                frames.pop();
                self.release(method);
                let Some(caller) = frames.last_mut() else { return Ok(Some(value)) };
                if let Some(v) = value {
                    caller.push(v);
                }
                caller.pc += 1;
                return Ok(None);
            }
            Insn::InvokeStatic(call @ Invoke { callee: Callee::Method(i), .. }) => {
                let args = frame.arguments(&call.sig.params)?;
                if frames.len() >= limit {
                    return Err(Stop::End(Outcome::Limit(LimitKind::Frames)));
                }
                let Some(target) = class.methods.get(*i) else { return internal() };
                let next = self.frame(target, &args)?;
                frames.push(next);
                return Ok(None);
            }
            Insn::InvokeStatic(call) | Insn::InvokeVirtual(call) | Insn::InvokeSpecial(call) => {
                let Callee::Shim(shim) = call.callee else { return internal() };
                let args = frame.arguments(&call.sig.params)?;
                let this = match insn {
                    Insn::InvokeStatic(_) => None,
                    _ => {
                        let this = frame.pop()?;
                        self.object(this)?;
                        Some(this)
                    }
                };
                if let Some(v) = self.shim(shim, this, &args)? {
                    frame.push(v);
                }
            }
            other => self.execute(frame, other)?,
        }
        frame.pc += 1;
        Ok(None)
    }
}

pub(crate) fn run(class: &Class, name: &str, descriptor: &str, args: &[Value], host: Host<'_>, limits: Limits) -> Report {
    let report = |outcome, method: &str, offset, steps| Report { outcome, method: method.to_string(), offset, steps };
    let entry = class.methods.iter().find(|m| &*m.name == name && &*m.descriptor == descriptor);
    let entry = entry.filter(|m| {
        m.sig.params.len() == args.len()
            && m.sig.params.iter().zip(args).all(|(p, v)| {
                matches!(
                    (p, v),
                    (Type::Int(_), Value::Int(_))
                        | (Type::Float, Value::Float(_))
                        | (Type::Long, Value::Long(_))
                        | (Type::Double, Value::Double(_))
                        | (Type::Ref(_), Value::Null)
                )
            })
    });
    let Some(entry) = entry else {
        return report(Outcome::Fault(Fault::NoEntry), name, 0, 0);
    };
    let mut machine = Machine {
        class,
        host,
        heap: Vec::new(),
        fields: class.fields.iter().map(|(_, t)| zero(t)).collect(),
        out: None,
        err: None,
        tape: None,
        memory: limits.memory,
        steps: limits.steps,
    };
    if limits.frames == 0 {
        return report(Outcome::Limit(LimitKind::Frames), name, 0, 0);
    }
    let mut frames = match machine.frame(entry, args) {
        Ok(first) => vec![first],
        Err(Stop::End(outcome)) => return report(outcome, name, 0, 0),
        Err(Stop::Throw(_)) => return report(Outcome::Fault(Fault::Internal), name, 0, 0),
    };
    loop {
        let (method, offset) = frames
            .last()
            .map_or(("", 0), |f| (&*f.method.name, f.method.offsets.get(f.pc).copied().unwrap_or(0)));
        if machine.steps == 0 {
            return report(Outcome::Limit(LimitKind::Steps), method, offset, limits.steps);
        }
        machine.steps -= 1;
        let outcome = machine.step(&mut frames, limits.frames);
        let steps = limits.steps - machine.steps;
        match outcome {
            Ok(None) => {}
            Ok(Some(value)) => return report(Outcome::Returned(value), method, offset, steps),
            Err(Stop::End(outcome)) => return report(outcome, method, offset, steps),
            Err(Stop::Throw(thrown)) => {
                if let Err(Stop::End(outcome)) = machine.unwind(&mut frames, thrown) {
                    return report(outcome, method, offset, limits.steps - machine.steps);
                }
            }
        }
    }
}
