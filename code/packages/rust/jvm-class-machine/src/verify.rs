//! The type-inferring verifier (JVMS §4.10.2), for class files with no
//! `StackMapTable`.
//!
//! ## The idea
//!
//! Run the method on *types* instead of values. At each instruction, check the
//! types it needs are there, then replace them with the types it produces:
//!
//! ```text
//!   stack [ ]          lload_0   ->  [Long, Long2]
//!   stack [Long,Long2] lload_2   ->  [Long, Long2, Long, Long2]
//!   stack [.. 4 words] ladd      ->  [Long, Long2]
//! ```
//!
//! Where two paths meet, the two type states are **merged**. If the merge
//! changes what was recorded there, that block is checked again, until nothing
//! changes (a fixed point).
//!
//! | at a join            | locals              | operand stack |
//! |----------------------|---------------------|---------------|
//! | same type            | kept                | kept          |
//! | two references       | common superclass   | common superclass |
//! | anything else        | unusable (`Top`)    | error         |
//! | different depths     |                     | error         |
//!
//! A `long` or `double` is two words, written `Long, Long2`. Using, overwriting
//! or splitting half of one is an error.
//!
//! Only reachable instructions have types, so only they are type checked (as
//! HotSpot's old verifier does). The structural checks in [`crate::decode`]
//! cover the rest.
//!
//! ## Cost
//!
//! A hostile class can declare 65535 locals and thousands of join points, so
//! every word walked is charged to the load's work budget and every recorded
//! state to its memory budget. A type is a fixed-size value: a class name in it
//! is a shared pointer, not a copy of the text.

use crate::decode::{Callee, Class, Elem, Insn, Kind, Method};
use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::intern::Names;
use crate::limits::Budget;
use crate::types::{self, Type};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
enum V {
    /// Unusable: never written, or two different types met here.
    Top,
    Int,
    Float,
    Long,
    Long2,
    Double,
    Double2,
    Null,
    Ref(Rc<str>),
    /// Made by the `new` at this instruction, `<init>` not yet run.
    Uninit(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    locals: Vec<V>,
    stack: Vec<V>,
}

/// The words a value of type `t` occupies.
fn words(t: &Type) -> &'static [V] {
    match t {
        Type::Int(_) => &[V::Int],
        Type::Float => &[V::Float],
        Type::Long => &[V::Long, V::Long2],
        Type::Double => &[V::Double, V::Double2],
        Type::Ref(_) => &[],
    }
}

fn of(t: &Type) -> Vec<V> {
    match t {
        Type::Ref(name) => vec![V::Ref(name.clone())],
        other => words(other).to_vec(),
    }
}

fn primitive(kind: Kind) -> Type {
    match kind {
        Kind::Int => Type::Int(b'I'),
        Kind::Float => Type::Float,
        Kind::Long => Type::Long,
        Kind::Double => Type::Double,
        Kind::Ref => Type::Ref(types::OBJECT.into()),
    }
}

/// The checks for one instruction in one method.
struct Frame<'a> {
    class: &'a Class,
    method: &'a Method,
    at: usize,
    state: State,
    names: &'a mut Names,
    budget: &'a mut Budget,
}

type Check<T = ()> = Result<T, LoadError>;

impl Frame<'_> {
    fn offset(&self) -> usize {
        self.method.offsets[self.at]
    }

    fn fail<T>(&self, code: LoadCode, detail: impl Into<String>) -> Check<T> {
        reject(code, &self.method.name, self.offset(), detail)
    }

    fn push_word(&mut self, v: V) -> Check {
        if self.state.stack.len() >= self.method.max_stack {
            return self.fail(LoadCode::StackDepth, format!("more than max_stack {}", self.method.max_stack));
        }
        self.state.stack.push(v);
        Ok(())
    }

    fn push(&mut self, t: &Type) -> Check {
        of(t).into_iter().try_for_each(|v| self.push_word(v))
    }

    fn pop_word(&mut self) -> Check<V> {
        match self.state.stack.pop() {
            Some(v) => Ok(v),
            None => self.fail(LoadCode::StackDepth, "operand stack underflow"),
        }
    }

    /// Is `v` usable as a reference of class `to`?
    fn check_ref(&self, v: &V, to: &str) -> Check {
        match v {
            V::Null => Ok(()),
            V::Ref(from) => match types::assignable(from, to, &self.class.name) {
                Some(true) => Ok(()),
                Some(false) => self.fail(LoadCode::Type, format!("{from} is not a {to}")),
                None => unmodelled(format!("whether {from} is a {to}"), &self.method.name, self.offset()),
            },
            V::Uninit(_) => self.fail(LoadCode::Uninitialised, "object used before <init>"),
            other => self.fail(LoadCode::Type, format!("expected {to}, found {other:?}")),
        }
    }

    /// Pop a value of type `t`.
    fn pop(&mut self, t: &Type) -> Check {
        if let Type::Ref(name) = t {
            let v = self.pop_word()?;
            return self.check_ref(&v, name);
        }
        for want in words(t).iter().rev() {
            let got = self.pop_word()?;
            if got != *want {
                return self.fail(LoadCode::Type, format!("expected {want:?}, found {got:?}"));
            }
        }
        Ok(())
    }

    /// Pop any reference, initialised or not.
    fn pop_reference(&mut self) -> Check<V> {
        match self.pop_word()? {
            v @ (V::Null | V::Ref(_) | V::Uninit(_)) => Ok(v),
            other => self.fail(LoadCode::Type, format!("expected a reference, found {other:?}")),
        }
    }

    /// Pop an initialised reference.
    fn pop_initialised(&mut self) -> Check<V> {
        match self.pop_reference()? {
            V::Uninit(_) => self.fail(LoadCode::Uninitialised, "object used before <init>"),
            v => Ok(v),
        }
    }

    fn check_local(&self, index: usize, width: usize) -> Check {
        if index + width > self.method.max_locals {
            return self.fail(LoadCode::Local, format!("local {index} is outside max_locals {}", self.method.max_locals));
        }
        Ok(())
    }

    /// Write a value's words from `index`, breaking any long or double that
    /// the write cuts in half.
    fn set_local(&mut self, index: usize, words: Vec<V>) {
        let is_first_half = |v: &V| matches!(v, V::Long | V::Double);
        if index > 0 && is_first_half(&self.state.locals[index - 1]) {
            self.state.locals[index - 1] = V::Top;
        }
        let end = index + words.len();
        if is_first_half(&self.state.locals[end - 1]) {
            if let Some(second) = self.state.locals.get_mut(end) {
                *second = V::Top;
            }
        }
        for (slot, v) in self.state.locals[index..end].iter_mut().zip(words) {
            *slot = v;
        }
    }

    fn load(&mut self, kind: Kind, index: usize) -> Check {
        let ty = primitive(kind);
        self.check_local(index, ty.words())?;
        if kind == Kind::Ref {
            return match self.state.locals[index].clone() {
                v @ (V::Null | V::Ref(_) | V::Uninit(_)) => self.push_word(v),
                other => self.fail(LoadCode::Local, format!("aload of a local holding {other:?}")),
            };
        }
        for (k, want) in words(&ty).iter().enumerate() {
            if self.state.locals[index + k] != *want {
                return self.fail(LoadCode::Local, format!("local {} holds {:?}, not {want:?}", index + k, self.state.locals[index + k]));
            }
        }
        self.push(&ty)
    }

    fn store(&mut self, kind: Kind, index: usize) -> Check {
        let ty = primitive(kind);
        self.check_local(index, ty.words())?;
        let values = if kind == Kind::Ref {
            vec![self.pop_reference()?]
        } else {
            self.pop(&ty)?;
            of(&ty)
        };
        self.set_local(index, values);
        Ok(())
    }

    /// Pop an array reference suitable for `elem`; give the element's class for
    /// a reference array, `None` when the array is `null`.
    fn pop_array(&mut self, elem: Elem) -> Check<Option<Rc<str>>> {
        let v = self.pop_initialised()?;
        let V::Ref(name) = &v else {
            return match v {
                V::Null => Ok(None),
                other => self.fail(LoadCode::Type, format!("expected an array, found {other:?}")),
            };
        };
        let ok = match elem {
            Elem::Byte => &**name == "[B",
            Elem::Int => &**name == "[I",
            Elem::Float => &**name == "[F",
            Elem::Long => &**name == "[J",
            Elem::Double => &**name == "[D",
            Elem::Ref => types::element(name).is_some(),
        };
        if !ok {
            return self.fail(LoadCode::Type, format!("{name} is not a {elem:?} array"));
        }
        let (element, bytes) = self.names.element(name);
        let offset = self.offset();
        self.budget.charge_memory(bytes, &self.method.name, offset)?;
        Ok(element)
    }

    /// Every copy of an uninitialised value becomes `to` (§4.10.2.4).
    fn replace(&mut self, from: &V, to: &V) {
        for v in self.state.locals.iter_mut().chain(self.state.stack.iter_mut()) {
            if v == from {
                *v = to.clone();
            }
        }
    }

    fn numeric(&mut self, kind: Kind, shift: bool) -> Check {
        let ty = primitive(kind);
        // A shift count is an int even when the value is a long.
        self.pop(if shift { &Type::Int(b'I') } else { &ty })?;
        self.pop(&ty)?;
        self.push(&ty)
    }

    /// Apply the instruction at `self.at` to `self.state`.
    fn step(&mut self) -> Check {
        use crate::decode::BinOp::{Shl, Shr, Ushr};
        let int = Type::Int(b'I');
        let method: &Method = self.method;
        let insn = &method.code[self.at];
        match insn {
            Insn::Null => self.push_word(V::Null),
            Insn::Int(_) => self.push(&int),
            Insn::Long(_) => self.push(&Type::Long),
            Insn::Float(_) => self.push(&Type::Float),
            Insn::Double(_) => self.push(&Type::Double),
            Insn::Str(_) => self.push_word(V::Ref(types::STRING.into())),
            Insn::Load(kind, index) => self.load(*kind, *index),
            Insn::Store(kind, index) => self.store(*kind, *index),
            Insn::ALoad(elem) => {
                self.pop(&int)?;
                let element = self.pop_array(*elem)?;
                match elem {
                    Elem::Byte | Elem::Int => self.push(&int),
                    Elem::Float => self.push(&Type::Float),
                    Elem::Long => self.push(&Type::Long),
                    Elem::Double => self.push(&Type::Double),
                    Elem::Ref => self.push_word(element.map_or(V::Null, V::Ref)),
                }
            }
            Insn::AStore(elem) => {
                match elem {
                    Elem::Byte | Elem::Int => self.pop(&int)?,
                    Elem::Float => self.pop(&Type::Float)?,
                    Elem::Long => self.pop(&Type::Long)?,
                    Elem::Double => self.pop(&Type::Double)?,
                    // The element class is checked when it runs (ArrayStoreException).
                    Elem::Ref => {
                        self.pop_initialised()?;
                    }
                }
                self.pop(&int)?;
                self.pop_array(*elem).map(drop)
            }
            Insn::Dup => {
                let v = self.pop_word()?;
                if matches!(v, V::Long | V::Long2 | V::Double | V::Double2) {
                    return self.fail(LoadCode::Type, "dup of half a long or double");
                }
                self.push_word(v.clone())?;
                self.push_word(v)
            }
            Insn::Dup2 => {
                let (b, a) = (self.pop_word()?, self.pop_word()?);
                // Either one two-word value or two one-word values.
                let pair = matches!((&a, &b), (V::Long, V::Long2) | (V::Double, V::Double2));
                let singles = [&a, &b].iter().all(|v| !matches!(v, V::Long | V::Long2 | V::Double | V::Double2));
                if !pair && !singles {
                    return self.fail(LoadCode::Type, "dup2 splits a long or double");
                }
                for v in [a.clone(), b.clone(), a, b] {
                    self.push_word(v)?;
                }
                Ok(())
            }
            Insn::Swap => {
                let (b, a) = (self.pop_word()?, self.pop_word()?);
                if [&a, &b].iter().any(|v| matches!(v, V::Long | V::Long2 | V::Double | V::Double2)) {
                    return self.fail(LoadCode::Type, "swap of half a long or double");
                }
                self.push_word(b)?;
                self.push_word(a)
            }
            Insn::Bin(kind, op) => self.numeric(*kind, matches!(op, Shl | Shr | Ushr)),
            Insn::Neg(kind) => {
                let ty = primitive(*kind);
                self.pop(&ty)?;
                self.push(&ty)
            }
            Insn::Convert(from, to) => {
                self.pop(&primitive(*from))?;
                self.push(&primitive(*to))
            }
            Insn::Lcmp => {
                self.pop(&Type::Long)?;
                self.pop(&Type::Long)?;
                self.push(&int)
            }
            Insn::Dcmp(_) => {
                self.pop(&Type::Double)?;
                self.pop(&Type::Double)?;
                self.push(&int)
            }
            Insn::If(..) => self.pop(&int),
            Insn::IfIcmp(..) => {
                self.pop(&int)?;
                self.pop(&int)
            }
            Insn::IfNull(_) => self.pop_initialised().map(drop),
            Insn::Goto(_) => Ok(()),
            Insn::Return(kind) => match (kind, &method.sig.ret) {
                (None, None) => Ok(()),
                (Some(Kind::Int), Some(t @ Type::Int(_)))
                | (Some(Kind::Float), Some(t @ Type::Float))
                | (Some(Kind::Long), Some(t @ Type::Long))
                | (Some(Kind::Double), Some(t @ Type::Double))
                | (Some(Kind::Ref), Some(t @ Type::Ref(_))) => self.pop(t),
                _ => self.fail(LoadCode::Type, "return does not match the method descriptor"),
            },
            Insn::GetStatic(_, ty) => self.push(ty),
            Insn::PutStatic(_, ty) => self.pop(ty),
            Insn::InvokeStatic(call) => {
                for p in call.sig.params.iter().rev() {
                    self.pop(p)?;
                }
                call.sig.ret.as_ref().map_or(Ok(()), |t| self.push(t))
            }
            Insn::InvokeVirtual(call) => {
                for p in call.sig.params.iter().rev() {
                    self.pop(p)?;
                }
                self.pop(&Type::Ref(call.owner.clone()))?;
                call.sig.ret.as_ref().map_or(Ok(()), |t| self.push(t))
            }
            Insn::InvokeSpecial(call) => {
                // Decoding refuses this; keep the refusal typed if it ever changes.
                if !matches!(call.callee, Callee::Shim(_)) {
                    return self.fail(LoadCode::Instruction, "invokespecial of a method of this class");
                }
                for p in call.sig.params.iter().rev() {
                    self.pop(p)?;
                }
                let target = self.pop_reference()?;
                let V::Uninit(site) = target else {
                    return self.fail(LoadCode::Uninitialised, "<init> on a value that is not a new object");
                };
                match self.method.code.get(site) {
                    Some(Insn::New(class)) if *class == call.owner => {
                        self.replace(&target, &V::Ref(class.clone()));
                        Ok(())
                    }
                    _ => self.fail(LoadCode::Uninitialised, "<init> of a different class than `new` named"),
                }
            }
            Insn::New(_) => {
                // An older object from this same `new` must not be confused
                // with the one made now.
                let made = V::Uninit(self.at);
                self.replace(&made, &V::Top);
                self.push_word(made)
            }
            Insn::NewArray(array, _) => {
                self.pop(&int)?;
                self.push_word(V::Ref(array.clone()))
            }
            Insn::ArrayLength => {
                match self.pop_initialised()? {
                    V::Null => {}
                    V::Ref(name) if name.starts_with('[') => {}
                    other => return self.fail(LoadCode::Type, format!("arraylength of {other:?}")),
                }
                self.push(&int)
            }
            Insn::Athrow => self.pop(&Type::Ref(types::THROWABLE.into())),
            Insn::CheckCast(class) => {
                self.pop_initialised()?;
                self.push_word(V::Ref(class.clone()))
            }
            Insn::InstanceOf(_) => {
                self.pop_initialised()?;
                self.push(&int)
            }
        }
    }
}

/// Where control can go after `insn` at `at`.
fn successors(insn: &Insn, at: usize) -> (Option<usize>, Option<usize>) {
    match insn {
        Insn::Goto(t) => (None, Some(*t)),
        Insn::Return(_) | Insn::Athrow => (None, None),
        Insn::If(_, t) | Insn::IfIcmp(_, t) | Insn::IfNull(t) => (Some(at + 1), Some(*t)),
        _ => (Some(at + 1), None),
    }
}

fn merge_value(a: &V, b: &V, this: &str, names: &mut Names) -> Option<V> {
    Some(match (a, b) {
        _ if a == b => a.clone(),
        (V::Null, V::Ref(r)) | (V::Ref(r), V::Null) => V::Ref(r.clone()),
        (V::Ref(x), V::Ref(y)) => V::Ref(types::merge(x, y, this, names)?),
        _ => V::Top,
    })
}

struct Dataflow<'a> {
    class: &'a Class,
    method: &'a Method,
    names: &'a mut Names,
    budget: &'a mut Budget,
    /// The state recorded on entry to each instruction reached by a branch, a
    /// handler or a fall-through from a branch.
    entry: Vec<Option<State>>,
    pending: Vec<usize>,
    /// Which instructions are in `pending`, so membership is one lookup.
    queued: Vec<bool>,
}

impl Dataflow<'_> {
    fn enqueue(&mut self, to: usize) {
        if let Some(queued) = self.queued.get_mut(to) {
            if !*queued {
                *queued = true;
                self.pending.push(to);
            }
        }
    }

    /// Merge `incoming` into the state at instruction `to`.
    fn flow(&mut self, to: usize, incoming: &State, from: usize) -> Check {
        let offset = self.method.offsets[from];
        let name: &str = &self.method.name;
        let Some(slot) = self.entry.get_mut(to) else {
            return reject(LoadCode::FallsOffEnd, name, offset, "control runs past the last instruction");
        };
        self.budget.charge_work(incoming.locals.len() + incoming.stack.len() + 1, name, offset)?;
        let Some(old) = slot else {
            *slot = Some(incoming.clone());
            self.enqueue(to);
            return Ok(());
        };
        if old.stack.len() != incoming.stack.len() {
            let detail = format!("stack depths {} and {} meet", old.stack.len(), incoming.stack.len());
            return reject(LoadCode::StackDepth, name, offset, detail);
        }
        let mut changed = false;
        let this = &self.class.name;
        let locals = old.locals.iter_mut().zip(&incoming.locals).map(|p| (p, false));
        let stack = old.stack.iter_mut().zip(&incoming.stack).map(|p| (p, true));
        for ((had, new), on_stack) in locals.chain(stack) {
            let Some(merged) = merge_value(had, new, this, self.names) else {
                return unmodelled(format!("the common superclass of {had:?} and {new:?}"), name, offset);
            };
            if on_stack && merged == V::Top {
                return reject(LoadCode::Type, name, offset, format!("stack types {had:?} and {new:?} meet"));
            }
            if merged != *had {
                *had = merged;
                changed = true;
            }
        }
        if changed {
            self.enqueue(to);
        }
        Ok(())
    }

    /// Check from instruction `start` to the next branch or join.
    fn block(&mut self, start: usize, leaders: &[bool]) -> Check {
        let Some(mut state) = self.entry[start].clone() else { return Ok(()) };
        let method = self.method;
        let mut at = start;
        loop {
            // §4.10.2.3: a handler starts with the locals of the protected
            // instruction and a stack holding only the thrown object.
            for c in &method.catches {
                if (c.start..c.end).contains(&at) {
                    if method.max_stack == 0 {
                        return reject(LoadCode::StackDepth, &method.name, method.offsets[at], "a handler needs max_stack 1");
                    }
                    let thrown = State { locals: state.locals.clone(), stack: vec![V::Ref(c.class.clone())] };
                    self.flow(c.target, &thrown, at)?;
                }
            }
            let cost = (state.locals.len() + method.catches.len()) / 16 + 1;
            self.budget.charge_work(cost, &method.name, method.offsets[at])?;
            let mut frame =
                Frame { class: self.class, method, at, state, names: &mut *self.names, budget: &mut *self.budget };
            frame.step()?;
            state = frame.state;
            let (next, target) = successors(&method.code[at], at);
            if let Some(target) = target {
                self.flow(target, &state, at)?;
            }
            match next {
                None => return Ok(()),
                Some(next) if leaders.get(next).copied().unwrap_or(true) => return self.flow(next, &state, at),
                Some(next) => at = next,
            }
        }
    }
}

/// Infer the types on entry to every block of one method, checking each
/// instruction on the way. The states returned are all the verifier kept.
fn infer(class: &Class, method: &Method, names: &mut Names, budget: &mut Budget) -> Check<Vec<Option<State>>> {
    let name: &str = &method.name;
    // Setting up the first state walks every local, even in a tiny method.
    budget.charge_work(method.max_locals + method.code.len(), name, 0)?;
    let mut locals = Vec::new();
    for p in &method.sig.params {
        locals.extend(of(p));
    }
    if locals.len() > method.max_locals {
        return reject(LoadCode::Local, name, 0, "parameters do not fit in max_locals");
    }

    // Block leaders: every place two paths could meet.
    let mut leaders = vec![false; method.code.len()];
    for (at, insn) in method.code.iter().enumerate() {
        let (next, target) = successors(insn, at);
        if let Some(t) = target {
            leaders[t] = true;
            if let Some(l) = next.and_then(|n| leaders.get_mut(n)) {
                *l = true;
            }
        }
    }
    for c in &method.catches {
        leaders[c.target] = true;
    }
    let Some(first) = leaders.first_mut() else {
        return reject(LoadCode::FallsOffEnd, name, 0, "a method with no instructions");
    };
    *first = true;

    // The recorded states are kept until the method is done: charge the most
    // they can take before making any.
    let states = leaders.iter().filter(|l| **l).count();
    let held = states
        .saturating_add(2)
        .saturating_mul(method.max_locals + method.max_stack)
        .saturating_mul(std::mem::size_of::<V>())
        .saturating_add(method.code.len().saturating_mul(std::mem::size_of::<Option<State>>()));
    budget.charge_memory(held, name, 0)?;

    locals.resize(method.max_locals, V::Top);
    let length = method.code.len();
    let mut flow = Dataflow {
        class,
        method,
        names,
        budget: &mut *budget,
        entry: vec![None; length],
        pending: Vec::new(),
        queued: vec![false; length],
    };
    flow.entry[0] = Some(State { locals, stack: Vec::new() });
    flow.enqueue(0);
    while let Some(at) = flow.pending.pop() {
        flow.queued[at] = false;
        flow.block(at, &leaders)?;
    }
    let states = flow.entry;
    budget.release_memory(held);
    Ok(states)
}

pub(crate) fn verify(class: &Class, names: &mut Names, budget: &mut Budget) -> Result<(), LoadError> {
    class.methods.iter().try_for_each(|m| infer(class, m, names, budget).map(drop))
}

#[cfg(test)]
#[path = "verify_memory_tests.rs"]
mod memory_tests;
