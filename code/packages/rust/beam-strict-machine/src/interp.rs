//! Running a checked module.
//!
//! The machine has what the BEAM has as far as our code can see it: X
//! registers, a stack of return addresses and Y frames, and a heap. The checker
//! has already proved that no instruction reads a register or a frame slot that
//! was not written, so what is left to check at run time is the *values*: a
//! `get_list` of something that is not a list, a BIF given the wrong type.
//! Those are faults, never guesses.

mod bifs;

use crate::decode::{Compare, Insn, Reg, Src, TypeTest, FORMS};
use crate::etf::Literal;
use crate::load::Module;
use crate::shims::{Shim, SHIMS};
use crate::term::{Heap, Incomparable, Term};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

/// The program's standard input, one byte at a time.
pub trait ByteInput {
    /// The next byte, or `None` at end of input.
    fn read_byte(&mut self) -> Result<Option<u8>, IoFailed>;
}

/// Where the program's output goes.
pub trait ByteOutput {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), IoFailed>;
}

/// The injected stream failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoFailed;

impl ByteInput for &[u8] {
    fn read_byte(&mut self) -> Result<Option<u8>, IoFailed> {
        let Some((&first, rest)) = self.split_first() else { return Ok(None) };
        *self = rest;
        Ok(Some(first))
    }
}

impl ByteOutput for Vec<u8> {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), IoFailed> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

/// The streams of one run. A `-noshell` `erl` writes program output to stdout.
pub struct Host<'a> {
    pub stdin: &'a mut dyn ByteInput,
    pub stdout: &'a mut dyn ByteOutput,
}

/// The budgets of one run. There is no default: the caller decides (SM18).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Instructions, plus list elements a library call walks.
    pub steps: u64,
    /// Bytes ever allocated, approximately.
    pub memory: usize,
    /// Calls that may be outstanding.
    pub frames: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    Steps,
    Memory,
    Frames,
}

/// An error the platform raised, not the program: an `untyped-error` cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Badarg,
    Badarith,
    FunctionClause,
    /// No such exported function.
    Undef,
    /// An instruction got a term of the wrong shape.
    BadTerm,
    /// An injected stream failed.
    Io,
}

/// A term handed in or out.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i128),
    Float(f64),
    Atom(String),
    Nil,
    /// A list, tuple or reference.
    Compound,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Returned(Value),
    /// `erlang:error(Atom)`: how our code raises a trap.
    Raised(String),
    Fault(Fault),
    /// Something only known at run time that the machine does not model.
    Unmodelled(String),
    Limit(LimitKind),
}

/// What one run did.
#[derive(Debug, Clone)]
pub struct Report {
    pub outcome: Outcome,
    /// The function and `Code` chunk offset of the last instruction.
    pub function: String,
    pub offset: usize,
    pub steps: u64,
    /// The instruction forms and shims that ran (`opcode name`, `m:f/a`).
    pub executed: BTreeSet<String>,
}

/// Why execution stops early.
pub(crate) enum Stop {
    Raised(String),
    Fault(Fault),
    Unmodelled(String),
    Limit(LimitKind),
}

impl From<Incomparable> for Stop {
    fn from(e: Incomparable) -> Self {
        match e {
            Incomparable::Steps => Stop::Limit(LimitKind::Steps),
            Incomparable::Unmodelled => Stop::Unmodelled("comparing these terms".into()),
        }
    }
}

pub(crate) fn unmodelled<T>(what: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Unmodelled(what.into()))
}

/// What an `atomics` or `ets` reference names.
pub(crate) enum Resource {
    Atomics(Vec<i64>),
    Ets(HashMap<i128, Term>),
}

/// Approximate bytes per kind of allocation.
const CONS_BYTES: usize = 2 * std::mem::size_of::<Term>();
const TERM_BYTES: usize = std::mem::size_of::<Term>();

pub(crate) struct Machine<'m, 'h> {
    pub module: &'m Module,
    pub heap: Heap,
    x: [Term; 256],
    /// Return addresses, and the Y frames of the functions that made one.
    returns: Vec<usize>,
    frames: Vec<Vec<Term>>,
    pub resources: Vec<Resource>,
    pub dictionary: HashMap<u32, Term>,
    /// The literal table, placed on the heap.
    literals: Vec<Term>,
    pub host: Host<'h>,
    pub steps_left: u64,
    memory_left: usize,
    max_frames: usize,
    ran_forms: Vec<bool>,
    ran_shims: Vec<bool>,
}

impl<'m, 'h> Machine<'m, 'h> {
    pub(crate) fn charge(&mut self, bytes: usize) -> Result<(), Stop> {
        self.memory_left = self.memory_left.checked_sub(bytes).ok_or(Stop::Limit(LimitKind::Memory))?;
        Ok(())
    }

    pub(crate) fn tick(&mut self) -> Result<(), Stop> {
        self.steps_left = self.steps_left.checked_sub(1).ok_or(Stop::Limit(LimitKind::Steps))?;
        Ok(())
    }

    pub(crate) fn cons(&mut self, head: Term, tail: Term) -> Result<Term, Stop> {
        self.charge(CONS_BYTES)?;
        let i = u32::try_from(self.heap.conses.len()).map_err(|_| Stop::Limit(LimitKind::Memory))?;
        self.heap.conses.push((head, tail));
        Ok(Term::Cons(i))
    }

    pub(crate) fn tuple(&mut self, items: Vec<Term>) -> Result<Term, Stop> {
        self.charge((items.len() + 1) * TERM_BYTES)?;
        let i = u32::try_from(self.heap.tuples.len()).map_err(|_| Stop::Limit(LimitKind::Memory))?;
        self.heap.tuples.push(items);
        Ok(Term::Tuple(i))
    }

    /// An atom that is certainly in the table (module text or well known).
    pub(crate) fn atom(&self, name: &str) -> Result<Term, Stop> {
        match self.module.atom(name) {
            Some(i) => Ok(Term::Atom(i)),
            None => unmodelled(format!("a run-time atom {name}")),
        }
    }

    /// The list of `bytes`, ending in `tail`.
    pub(crate) fn list(&mut self, items: &[Term], mut tail: Term) -> Result<Term, Stop> {
        for &item in items.iter().rev() {
            tail = self.cons(item, tail)?;
        }
        Ok(tail)
    }

    fn literal(&mut self, l: &Literal) -> Result<Term, Stop> {
        Ok(match l {
            Literal::Float(f) => Term::Float(*f),
            Literal::Atom(a) => self.atom(a)?,
            Literal::Nil => Term::Nil,
            Literal::String(bytes) => {
                let items: Vec<Term> = bytes.iter().map(|&b| Term::Int(i128::from(b))).collect();
                self.list(&items, Term::Nil)?
            }
            Literal::List(items) => {
                let items: Vec<Term> = items.iter().map(|i| self.literal(i)).collect::<Result<_, _>>()?;
                self.list(&items, Term::Nil)?
            }
        })
    }

    fn get(&self, src: Src) -> Term {
        match src {
            Src::Reg(Reg::X(i)) => self.x[usize::from(i)],
            Src::Reg(Reg::Y(i)) => {
                self.frames.last().and_then(|f| f.get(usize::from(i))).copied().unwrap_or(Term::Nil)
            }
            Src::Int(v) => Term::Int(v),
            Src::Atom(a) => Term::Atom(a),
            Src::Nil => Term::Nil,
            Src::Literal(i) => self.literals[i as usize],
        }
    }

    fn set(&mut self, reg: Reg, value: Term) {
        match reg {
            Reg::X(i) => self.x[usize::from(i)] = value,
            Reg::Y(i) => {
                // The checker proved the slot is there.
                if let Some(slot) = self.frames.last_mut().and_then(|f| f.get_mut(usize::from(i))) {
                    *slot = value;
                }
            }
        }
    }

    fn call(&mut self, return_to: usize) -> Result<(), Stop> {
        if self.returns.len() >= self.max_frames {
            return Err(Stop::Limit(LimitKind::Frames));
        }
        self.charge(std::mem::size_of::<usize>())?;
        self.returns.push(return_to);
        Ok(())
    }

    /// Execute from `pc` until the outermost function returns.
    fn execute(&mut self, pc: &mut usize) -> Result<Term, Stop> {
        let module = self.module;
        loop {
            let at = *pc;
            self.tick()?;
            self.ran_forms[usize::from(module.forms[at])] = true;
            let mut next = at + 1;
            match module.code[at] {
                Insn::Label(_) => {}
                // The checker proved nothing reaches these.
                Insn::FuncInfo { .. } | Insn::IntCodeEnd => return Err(Stop::Fault(Fault::FunctionClause)),
                Insn::Move { src, dst } => {
                    let v = self.get(src);
                    self.set(dst, v);
                }
                Insn::Compare { test, fail, a, b } => {
                    let (a, b) = (self.get(a), self.get(b));
                    let holds = match test {
                        Compare::ExactEq => self.heap.exact_eq(a, b, &mut self.steps_left)?,
                        Compare::ExactNe => !self.heap.exact_eq(a, b, &mut self.steps_left)?,
                        Compare::Lt => self.heap.order(a, b, &module.atoms.text, &mut self.steps_left)? == Ordering::Less,
                        Compare::Ge => self.heap.order(a, b, &module.atoms.text, &mut self.steps_left)? != Ordering::Less,
                    };
                    if !holds {
                        next = fail as usize;
                    }
                }
                Insn::TypeTest { test, fail, src } => {
                    let v = self.get(src);
                    let holds = match test {
                        TypeTest::Integer => matches!(v, Term::Int(_)),
                        TypeTest::Nil => v == Term::Nil,
                        TypeTest::NonemptyList => matches!(v, Term::Cons(_)),
                    };
                    if !holds {
                        next = fail as usize;
                    }
                }
                Insn::Jump { target } => next = target as usize,
                Insn::GetList { src, head, tail } => {
                    let Term::Cons(i) = self.get(src) else { return Err(Stop::Fault(Fault::BadTerm)) };
                    let (h, t) = self.heap.conses[i as usize];
                    self.set(head, h);
                    self.set(tail, t);
                }
                Insn::GetTupleElement { src, index, dst } => {
                    let Term::Tuple(i) = self.get(src) else { return Err(Stop::Fault(Fault::BadTerm)) };
                    let Some(&v) = self.heap.tuples[i as usize].get(index as usize) else {
                        return Err(Stop::Fault(Fault::BadTerm));
                    };
                    self.set(dst, v);
                }
                Insn::PutList { head, tail, dst } => {
                    let (h, t) = (self.get(head), self.get(tail));
                    let v = self.cons(h, t)?;
                    self.set(dst, v);
                }
                Insn::TestHeap { .. } => {}
                Insn::GcBif { import, arity, args, dst, .. } => {
                    let values = [self.get(args[0]), self.get(args[1])];
                    let v = self.shim(import, &values[..usize::from(arity)])?;
                    self.set(dst, v);
                }
                Insn::Allocate { slots, .. } => {
                    self.charge((slots as usize + 1) * TERM_BYTES)?;
                    self.frames.push(vec![Term::Nil; slots as usize]);
                }
                Insn::Deallocate { .. } => {
                    self.frames.pop();
                }
                Insn::Return => match self.returns.pop() {
                    Some(to) => next = to,
                    None => return Ok(self.x[0]),
                },
                Insn::Call { target, .. } => {
                    self.call(next)?;
                    next = target as usize;
                }
                Insn::CallExt { arity, import } => {
                    let values = self.x[..arity as usize].to_vec();
                    if module.shim(import) == Shim::Apply {
                        self.ran_shims[module.imports[import as usize]] = true;
                        let target = self.apply(&values)?;
                        self.call(next)?;
                        next = target;
                    } else {
                        self.x[0] = self.shim(import, &values)?;
                    }
                }
            }
            *pc = next;
        }
    }

    /// `erlang:apply(Module, Function, Args)` within this module: place the
    /// arguments and return the entry to continue at.
    fn apply(&mut self, args: &[Term]) -> Result<usize, Stop> {
        let [Term::Atom(m), Term::Atom(f), list] = *args else { return Err(Stop::Fault(Fault::Badarg)) };
        if m != 0 {
            return unmodelled("apply of another module");
        }
        let items = self.proper_list(list)?;
        let found = self.module.exports.get(&(f, items.len() as u32));
        let Some(&i) = found else { return Err(Stop::Fault(Fault::Undef)) };
        self.x[..items.len()].copy_from_slice(&items);
        Ok(self.module.functions[i].entry())
    }

    fn value(&self, t: Term) -> Value {
        match t {
            Term::Int(v) => Value::Int(v),
            Term::Float(v) => Value::Float(v),
            Term::Atom(a) => Value::Atom(self.module.atoms.text[a as usize].clone()),
            Term::Nil => Value::Nil,
            _ => Value::Compound,
        }
    }
}

impl Module {
    /// Run the exported function `name` with `args`, as
    /// `name(Arg1, ..)` typed at the `erl` shell would. Every limit is supplied
    /// by the caller.
    pub fn run(&self, name: &str, args: &[Value], host: Host<'_>, limits: Limits) -> Report {
        let mut machine = Machine {
            module: self,
            heap: Heap::default(),
            x: [Term::Nil; 256],
            returns: Vec::new(),
            frames: Vec::new(),
            resources: Vec::new(),
            dictionary: HashMap::new(),
            literals: Vec::new(),
            host,
            steps_left: limits.steps,
            memory_left: limits.memory,
            max_frames: limits.frames,
            ran_forms: vec![false; FORMS.len()],
            ran_shims: vec![false; SHIMS.len()],
        };
        let mut pc = usize::MAX;
        let result = machine.start(name, args, &mut pc);
        let outcome = match result {
            Ok(t) => Outcome::Returned(machine.value(t)),
            Err(Stop::Raised(k)) => Outcome::Raised(k),
            Err(Stop::Fault(f)) => Outcome::Fault(f),
            Err(Stop::Unmodelled(w)) => Outcome::Unmodelled(w),
            Err(Stop::Limit(l)) => Outcome::Limit(l),
        };
        let mut executed = BTreeSet::new();
        executed.extend(FORMS.iter().zip(&machine.ran_forms).filter(|p| *p.1).map(|p| p.0.name.to_string()));
        executed.extend(
            SHIMS.iter().zip(&machine.ran_shims).filter(|p| *p.1).map(|p| {
                format!("{}:{}/{}", p.0.module, p.0.name, p.0.arity)
            }),
        );
        Report {
            outcome,
            function: self.function_at(pc).map(|f| self.atoms.text[f.name as usize].clone()).unwrap_or_default(),
            offset: self.offsets.get(pc).copied().unwrap_or(0),
            steps: limits.steps - machine.steps_left,
            executed,
        }
    }
}

impl Machine<'_, '_> {
    fn start(&mut self, name: &str, args: &[Value], pc: &mut usize) -> Result<Term, Stop> {
        let module = self.module;
        let entry = module
            .atom(name)
            .and_then(|a| module.exports.get(&(a, u32::try_from(args.len()).ok()?)))
            .ok_or(Stop::Fault(Fault::Undef))?;
        *pc = module.functions[*entry].entry();
        for l in &module.literals {
            let t = self.literal(l)?;
            self.literals.push(t);
        }
        for (i, a) in args.iter().enumerate() {
            self.x[i] = match a {
                Value::Int(v) => Term::Int(*v),
                Value::Float(v) if v.is_finite() => Term::Float(*v),
                Value::Atom(a) => self.atom(a)?,
                Value::Nil => Term::Nil,
                _ => return Err(Stop::Fault(Fault::Badarg)),
            };
        }
        self.execute(pc)
    }
}
