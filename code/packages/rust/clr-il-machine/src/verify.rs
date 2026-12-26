//! The loader's second half: the Partition III §1.8 verifier, for the forms
//! the parser accepts.
//!
//! Every instruction gets one *stack shape* on entry: a list of verification
//! types. A worklist walks every path, and where two paths meet, the shapes
//! must agree:
//!
//! ```text
//!     br A          [ ]                        [ int32 ]
//!   ...          ──────────> A: [ ]   but   ──────────────> A: [ ]   rejected
//! ```
//!
//! Code nothing reaches is checked too, starting from an empty stack (SM07).
//! Locals and arguments have declared types and `.locals init`, so only the
//! evaluation stack needs tracking.

use crate::ast::*;
use crate::error::{LoadCode, LoadError};
use crate::shims::SHIMS;

/// A verification type: what one stack slot may hold.
#[derive(Debug, Clone, PartialEq)]
enum V {
    I4,
    I8,
    /// `native int`, which `ldlen` pushes.
    Native,
    /// Partition III's `F`: any floating-point value.
    F,
    Null,
    /// An object reference of a known type.
    Obj(Ty),
    /// A managed pointer.
    Ptr(Ty),
}

fn stack_type(ty: &Ty) -> V {
    match ty {
        Ty::Bool | Ty::Char | Ty::UInt8 | Ty::Int32 | Ty::Void => V::I4,
        Ty::Int64 => V::I8,
        Ty::Float32 | Ty::Float64 => V::F,
        Ty::ByRef(t) => V::Ptr((**t).clone()),
        reference => V::Obj(reference.clone()),
    }
}

/// May a stack value be stored where `ty` is declared?
fn assignable(value: &V, ty: &Ty) -> bool {
    match (value, ty) {
        (V::Null, t) => t.is_reference(),
        (V::Obj(from), t) => reference_assignable(from, t),
        (V::Native | V::Ptr(_), Ty::Bool | Ty::Char | Ty::UInt8 | Ty::Int32) => false,
        (v, t) => *v == stack_type(t),
    }
}

pub(crate) fn reference_assignable(from: &Ty, to: &Ty) -> bool {
    match (from, to) {
        _ if from == to => true,
        (_, Ty::Object) => from.is_reference(),
        (Ty::Class(Class::CultureInfo), Ty::Class(Class::FormatProvider)) => true,
        // Array covariance, for reference elements only.
        (Ty::Array(a), Ty::Array(b)) => a.is_reference() && reference_assignable(a, b),
        _ => false,
    }
}

fn merge(a: &V, b: &V) -> Option<V> {
    match (a, b) {
        _ if a == b => Some(a.clone()),
        (V::Null, V::Obj(t)) | (V::Obj(t), V::Null) => Some(V::Obj(t.clone())),
        (V::Obj(_), V::Obj(_)) => Some(V::Obj(Ty::Object)),
        _ => None,
    }
}

/// Hostile-input bound: stack slots kept across all instructions of a method.
const MAX_STATE_SLOTS: usize = 1 << 20;

pub(crate) fn verify(module: &Module) -> Result<(), LoadError> {
    for method in &module.methods {
        Verifier { module, method }.run()?;
    }
    Ok(())
}

struct Verifier<'m> {
    module: &'m Module,
    method: &'m Method,
}

impl Verifier<'_> {
    fn error(&self, code: LoadCode, pc: usize, detail: impl Into<String>) -> LoadError {
        let line = self
            .method
            .code
            .get(pc)
            .map_or(self.method.line, |i| i.line);
        LoadError::Rejected {
            code,
            method: self.method.name.clone(),
            line,
            detail: detail.into(),
        }
    }

    fn run(&self) -> Result<(), LoadError> {
        let len = self.method.code.len();
        if len == 0 {
            return Err(self.error(LoadCode::FallsOffEnd, 0, "empty method body"));
        }
        let mut states: Vec<Option<Vec<V>>> = vec![None; len];
        let mut work = Vec::new();
        let mut first_unseen = 0;
        let mut kept = 0usize;
        while first_unseen < len {
            if states[first_unseen].is_none() {
                states[first_unseen] = Some(Vec::new());
                work.push(first_unseen);
            }
            while let Some(pc) = work.pop() {
                let mut stack = states[pc].clone().unwrap_or_default();
                kept = kept.saturating_add(stack.len());
                if kept > MAX_STATE_SLOTS {
                    return Err(LoadError::Unmodelled {
                        what: "a method needing more than 2^20 verifier stack slots".into(),
                        method: self.method.name.clone(),
                        line: self.method.line,
                    });
                }
                let (falls, target) = self.step(pc, &mut stack)?;
                let next = if falls {
                    if pc + 1 >= len {
                        return Err(self.error(
                            LoadCode::FallsOffEnd,
                            pc,
                            "control leaves the method",
                        ));
                    }
                    Some(pc + 1)
                } else {
                    None
                };
                for to in next.into_iter().chain(target) {
                    self.flow(&mut states, &mut work, to, &stack)?;
                }
            }
            first_unseen += 1;
        }
        Ok(())
    }

    fn flow(
        &self,
        states: &mut [Option<Vec<V>>],
        work: &mut Vec<usize>,
        to: usize,
        stack: &[V],
    ) -> Result<(), LoadError> {
        let Some(old) = &states[to] else {
            states[to] = Some(stack.to_vec());
            work.push(to);
            return Ok(());
        };
        if old.len() != stack.len() {
            let detail = format!("stack depth {} meets {}", old.len(), stack.len());
            return Err(self.error(LoadCode::StackDisagreement, to, detail));
        }
        let merged: Option<Vec<V>> = old.iter().zip(stack).map(|(a, b)| merge(a, b)).collect();
        let merged = merged.ok_or_else(|| {
            self.error(
                LoadCode::StackDisagreement,
                to,
                format!("{old:?} meets {stack:?}"),
            )
        })?;
        if &merged != old {
            states[to] = Some(merged);
            work.push(to);
        }
        Ok(())
    }

    fn pop(&self, pc: usize, stack: &mut Vec<V>) -> Result<V, LoadError> {
        stack
            .pop()
            .ok_or_else(|| self.error(LoadCode::StackUnderflow, pc, "pop from an empty stack"))
    }

    fn pop_as(&self, pc: usize, stack: &mut Vec<V>, ty: &Ty) -> Result<(), LoadError> {
        let v = self.pop(pc, stack)?;
        if assignable(&v, ty) {
            Ok(())
        } else {
            Err(self.error(
                LoadCode::TypeMismatch,
                pc,
                format!("{v:?} where {ty:?} is needed"),
            ))
        }
    }

    fn mismatch(&self, pc: usize, what: &str, values: &[&V]) -> LoadError {
        self.error(LoadCode::TypeMismatch, pc, format!("{what} of {values:?}"))
    }

    /// `int32` or `native int`: array indices and lengths.
    fn pop_index(&self, pc: usize, stack: &mut Vec<V>) -> Result<(), LoadError> {
        match self.pop(pc, stack)? {
            V::I4 | V::Native => Ok(()),
            v => Err(self.mismatch(pc, "index", &[&v])),
        }
    }

    /// Partition III §1.5: which operand pairs a comparison takes.
    fn comparable(&self, pc: usize, cmp: Cmp, a: &V, b: &V) -> Result<(), LoadError> {
        let ok = match (a, b) {
            (V::I4 | V::Native, V::I4 | V::Native) | (V::I8, V::I8) | (V::F, V::F) => true,
            // References: equality, and the `cgt.un null` idiom for "not null".
            (V::Obj(_) | V::Null, V::Obj(_) | V::Null) => {
                matches!(cmp, Cmp::Eq | Cmp::NeUn | Cmp::GtUn)
            }
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            Err(self.mismatch(pc, "comparison", &[a, b]))
        }
    }

    /// The element type an array instruction needs, given the array's.
    fn element(&self, pc: usize, elem: Elem, array: &V) -> Result<Option<Ty>, LoadError> {
        let element = match array {
            V::Null => return Ok(None),
            V::Obj(Ty::Array(e)) => (**e).clone(),
            v => return Err(self.mismatch(pc, "array access", &[v])),
        };
        let ok = match elem {
            Elem::Ref => element.is_reference(),
            Elem::I1 | Elem::U1 => matches!(element, Ty::UInt8 | Ty::Bool),
            Elem::I4 => element == Ty::Int32,
            Elem::I8 => element == Ty::Int64,
            Elem::R4 => element == Ty::Float32,
            Elem::R8 => element == Ty::Float64,
        };
        if ok {
            Ok(Some(element))
        } else {
            Err(self.error(
                LoadCode::TypeMismatch,
                pc,
                format!("{elem:?} access to {element:?}[]"),
            ))
        }
    }

    /// Apply one instruction to the stack. Returns whether control can fall
    /// through, and the branch target if there is one.
    fn step(&self, pc: usize, s: &mut Vec<V>) -> Result<(bool, Option<usize>), LoadError> {
        let method = self.method;
        let mut falls = true;
        let mut target = None;
        match &method.code[pc].op {
            Op::LdArg(i) => s.push(stack_type(&method.params[*i])),
            Op::StArg(i) => self.pop_as(pc, s, &method.params[*i])?,
            Op::LdLoc(i) => s.push(stack_type(&method.locals[*i])),
            Op::StLoc(i) => self.pop_as(pc, s, &method.locals[*i])?,
            Op::LdLocA(i) => s.push(V::Ptr(method.locals[*i].clone())),
            Op::LdcI4(_) => s.push(V::I4),
            Op::LdcI8(_) => s.push(V::I8),
            Op::LdcR4(_) | Op::LdcR8(_) => s.push(V::F),
            Op::LdStr(_) => s.push(V::Obj(Ty::String)),
            Op::LdNull => s.push(V::Null),
            Op::Bin(op) => {
                let b = self.pop(pc, s)?;
                let a = self.pop(pc, s)?;
                let integer_only = matches!(
                    op,
                    BinOp::And
                        | BinOp::Or
                        | BinOp::Xor
                        | BinOp::AddOvf
                        | BinOp::SubOvf
                        | BinOp::MulOvf
                );
                let result = match (&a, &b) {
                    (V::I4, V::I4) => V::I4,
                    (V::I8, V::I8) => V::I8,
                    (V::Native, V::Native | V::I4) | (V::I4, V::Native) => V::Native,
                    (V::F, V::F) if !integer_only => V::F,
                    _ => return Err(self.mismatch(pc, "arithmetic", &[&a, &b])),
                };
                s.push(result);
            }
            Op::Shift(_) => {
                let amount = self.pop(pc, s)?;
                let value = self.pop(pc, s)?;
                if !matches!(amount, V::I4 | V::Native)
                    || !matches!(value, V::I4 | V::I8 | V::Native)
                {
                    return Err(self.mismatch(pc, "shift", &[&value, &amount]));
                }
                s.push(value);
            }
            Op::Neg | Op::Not => {
                let v = self.pop(pc, s)?;
                let float_ok = method.code[pc].op == Op::Neg;
                if !(matches!(v, V::I4 | V::I8 | V::Native) || (float_ok && v == V::F)) {
                    return Err(self.mismatch(pc, "unary operator", &[&v]));
                }
                s.push(v);
            }
            Op::Compare(cmp) => {
                let b = self.pop(pc, s)?;
                let a = self.pop(pc, s)?;
                self.comparable(pc, *cmp, &a, &b)?;
                s.push(V::I4);
            }
            Op::Br(t) => {
                falls = false;
                target = Some(*t);
            }
            Op::BrTrue(t) | Op::BrFalse(t) => {
                let v = self.pop(pc, s)?;
                if v == V::F {
                    return Err(self.mismatch(pc, "brtrue/brfalse", &[&v]));
                }
                target = Some(*t);
            }
            Op::BrCmp(cmp, t) => {
                let b = self.pop(pc, s)?;
                let a = self.pop(pc, s)?;
                self.comparable(pc, *cmp, &a, &b)?;
                target = Some(*t);
            }
            Op::Conv(conv) => {
                let v = self.pop(pc, s)?;
                if !matches!(v, V::I4 | V::I8 | V::Native | V::F) {
                    return Err(self.mismatch(pc, "conversion", &[&v]));
                }
                s.push(match conv {
                    Conv::I4 | Conv::U1 | Conv::U2 | Conv::OvfI4 => V::I4,
                    Conv::I8 | Conv::OvfI8 => V::I8,
                    Conv::R8 => V::F,
                });
            }
            Op::Pop => {
                self.pop(pc, s)?;
            }
            Op::Ret => {
                falls = false;
                if method.ret != Ty::Void {
                    self.pop_as(pc, s, &method.ret)?;
                }
                if !s.is_empty() {
                    let detail = format!("{} values left on the stack at ret", s.len());
                    return Err(self.error(LoadCode::TypeMismatch, pc, detail));
                }
            }
            Op::Throw => {
                falls = false;
                self.pop_as(pc, s, &Ty::Object)?;
                s.clear();
            }
            Op::Call(callee) => self.call(pc, *callee, s)?,
            Op::NewException => {
                self.pop_as(pc, s, &Ty::String)?;
                s.push(V::Obj(Ty::Class(Class::Exception)));
            }
            Op::Box(ty) => {
                self.pop_as(pc, s, ty)?;
                s.push(V::Obj(Ty::Object));
            }
            Op::UnboxAny(ty) => {
                self.pop_as(pc, s, &Ty::Object)?;
                s.push(stack_type(ty));
            }
            Op::CastClass(ty) | Op::IsInst(ty) => {
                self.pop_as(pc, s, &Ty::Object)?;
                s.push(V::Obj(ty.clone()));
            }
            Op::NewArr(ty) => {
                self.pop_index(pc, s)?;
                s.push(V::Obj(Ty::Array(Box::new(ty.clone()))));
            }
            Op::LdLen => {
                match self.pop(pc, s)? {
                    V::Obj(Ty::Array(_)) | V::Null => {}
                    v => return Err(self.mismatch(pc, "ldlen", &[&v])),
                }
                s.push(V::Native);
            }
            Op::LdElem(elem) => {
                self.pop_index(pc, s)?;
                let array = self.pop(pc, s)?;
                let element = self.element(pc, *elem, &array)?;
                s.push(match elem {
                    Elem::Ref => element.map_or(V::Null, V::Obj),
                    Elem::I1 | Elem::U1 | Elem::I4 => V::I4,
                    Elem::I8 => V::I8,
                    Elem::R4 | Elem::R8 => V::F,
                });
            }
            Op::StElem(elem) => {
                let value = self.pop(pc, s)?;
                self.pop_index(pc, s)?;
                let array = self.pop(pc, s)?;
                self.element(pc, *elem, &array)?;
                let ok = match elem {
                    // The element type is checked at run time (covariance).
                    Elem::Ref => matches!(value, V::Obj(_) | V::Null),
                    Elem::I1 | Elem::U1 | Elem::I4 => value == V::I4,
                    Elem::I8 => value == V::I8,
                    Elem::R4 | Elem::R8 => value == V::F,
                };
                if !ok {
                    return Err(self.mismatch(pc, "stelem", &[&value]));
                }
            }
            Op::StIndI4 => {
                let value = self.pop(pc, s)?;
                let address = self.pop(pc, s)?;
                if value != V::I4 || address != V::Ptr(Ty::Int32) {
                    return Err(self.mismatch(pc, "stind.i4", &[&address, &value]));
                }
            }
            Op::LdSFld(f) => s.push(stack_type(&self.module.fields[*f])),
            Op::StSFld(f) => self.pop_as(pc, s, &self.module.fields[*f])?,
        }
        if s.len() > method.maxstack {
            let detail = format!("depth {} exceeds .maxstack {}", s.len(), method.maxstack);
            return Err(self.error(LoadCode::StackOverflow, pc, detail));
        }
        Ok((falls, target))
    }

    /// Pop the arguments (and `this`), push the result.
    fn call(&self, pc: usize, callee: Callee, s: &mut Vec<V>) -> Result<(), LoadError> {
        match callee {
            Callee::Method(index) => {
                let m = &self.module.methods[index];
                for p in m.params.iter().rev() {
                    self.pop_as(pc, s, p)?;
                }
                if m.ret != Ty::Void {
                    s.push(stack_type(&m.ret));
                }
            }
            Callee::Shim(shim) => {
                let text = SHIMS.iter().find(|r| r.0 == shim).map_or("", |r| r.1);
                let sig = Signature::of(text);
                for p in sig.params.iter().rev() {
                    self.pop_as(pc, s, p)?;
                }
                if let Some(this) = sig.this {
                    let v = self.pop(pc, s)?;
                    let ok = match (&this, &v) {
                        // A value type's method takes its address.
                        (Ty::Float64, V::Ptr(Ty::Float64)) => true,
                        (Ty::Float64, _) => false,
                        _ => assignable(&v, &this),
                    };
                    if !ok {
                        return Err(self.mismatch(pc, "this argument", &[&v]));
                    }
                }
                if sig.ret != Ty::Void {
                    s.push(stack_type(&sig.ret));
                }
            }
        }
        Ok(())
    }
}

/// A shim row, read back as types. The table is ours, so the grammar is small.
struct Signature {
    this: Option<Ty>,
    ret: Ty,
    params: Vec<Ty>,
}

impl Signature {
    fn of(text: &str) -> Signature {
        let (instance, text) = match text.strip_prefix("instance ") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (ret, rest) = text.split_once(' ').unwrap_or(("void", text));
        let (owner, rest) = rest.split_once("::").unwrap_or((rest, ""));
        let params = rest
            .split_once('(')
            .map_or("", |p| p.1)
            .trim_end_matches(')');
        let this = instance.then_some(match owner {
            "System.String" => Ty::String,
            "System.Double" => Ty::Float64,
            "System.IO.TextReader" => Ty::Class(Class::TextReader),
            "System.IO.Stream" => Ty::Class(Class::Stream),
            _ => Ty::Class(Class::TextWriter),
        });
        Signature {
            this,
            ret: short(ret),
            params: params
                .split(',')
                .filter(|p| !p.is_empty())
                .map(short)
                .collect(),
        }
    }
}

fn short(text: &str) -> Ty {
    if let Some(e) = text.strip_suffix("[]") {
        return Ty::Array(Box::new(short(e)));
    }
    if let Some(e) = text.strip_suffix('&') {
        return Ty::ByRef(Box::new(short(e)));
    }
    match text {
        "bool" => Ty::Bool,
        "char" => Ty::Char,
        "uint8" => Ty::UInt8,
        "int32" => Ty::Int32,
        "int64" => Ty::Int64,
        "float64" => Ty::Float64,
        "string" => Ty::String,
        "class:TextWriter" => Ty::Class(Class::TextWriter),
        "class:TextReader" => Ty::Class(Class::TextReader),
        "class:Stream" => Ty::Class(Class::Stream),
        "class:CultureInfo" => Ty::Class(Class::CultureInfo),
        "class:FormatProvider" => Ty::Class(Class::FormatProvider),
        "class:Encoding" => Ty::Class(Class::Encoding),
        _ => Ty::Void,
    }
}
