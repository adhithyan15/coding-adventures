//! # Running a `machine`, and `set<f>` (VER04y 3.5, 3.7 and 4)
//!
//! A machine is a state, an input, and pure models over them.  This module is the
//! evaluator's side of it: apply `step` to a state once for each element of an input
//! trace, and ask whether a state satisfies `init`.
//!
//! ```text
//!   s0 --step(s0, i0)--> s1 --step(s1, i1)--> s2  ...  --step(s[n-1], i[n-1])--> s[n]
//!
//!   run_machine(M, s0, [i0, .., i[n-1]])  =  [s1, s2, .., s[n]]
//! ```
//!
//! A worked example, the accumulator of VER04y 4.4 (`{CY, ACC} <- ACC + b + CY`):
//!
//! ```text
//!   state (acc, cy)   input (add, b)     next state
//!   (0, F)            (T, 9)             (9, F)
//!   (9, F)            (T, 8)             (1, T)      9 + 8 = 17 = 1_0001
//!   (1, T)            (F, 7)             (1, T)      hold
//! ```
//!
//! `init` is a **predicate**, not a value (VER04y 4.2), so there is no "the initial
//! state" to start from: the caller names a state, and may ask
//! [`Evaluator::machine_init_holds`] about it first.  `run_machine` does not require
//! it, because a lock-step run must be able to start anywhere.
//!
//! ## What is refused, and when
//!
//! Everything a caller hands in is untrusted.  In order:
//!
//! ```text
//!   the lane and the profile      W0809, W0814
//!   the document does not check   W0815 W0816 W0817 (W0702 for other checker codes)
//!   no machine of that name       W0702
//!   the trace is longer than the whole work budget                        W0703
//!   the state, or any input, is not a value of the declared type          W0702
//!   then, step by step: work, depth, data and copy budgets                W0703
//! ```
//!
//! No step runs before every value of the trace has been checked against its type,
//! so a malformed trace never yields a partial result.
//!
//! ## One budget for one run
//!
//! A call is one evaluation instance: the meters are reset on entry and then shared
//! by all `n` steps (VER04y 3.7: work and depth are charged as for any model call).
//! So the cost of a hostile trace is bounded by [`CodegenLimits`] whatever its
//! length, and `work_used` afterwards is the cost of the run.  A longer run than the
//! budget allows is made of several calls, each started from the last state of the
//! one before.
//!
//! Work, depth and the data meter are one budget for the run.  The evaluator also
//! has a host-side meter for the deep copies it makes (64 MiB per evaluation), and
//! a run splits that into three, because copies made inside a step are gone when
//! the step ends while the returned states are not:
//!
//! ```text
//!   copies inside one step          64 MiB     as for any one evaluation
//!   all copies over the whole run    1 GiB     bounds the time spent copying
//!   the states returned             64 MiB     bounds the memory of the result
//! ```

use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::checker::{check_hardware_with_machine_limits, CheckedMachine, CheckerLimits, Type};
use crate::checker::{CheckerError, DiagnosticCode as CheckCode, MachineLimits};

/// The checked machines of a document, by name.
pub(super) type Machines = BTreeMap<String, CheckedMachine>;

/// How much of a caller's machine name a diagnostic repeats.
const NAME_ECHO_CHARS: usize = 64;

/// How deep [`same_shape`] looks.  A hardware value nests at most four levels
/// (VER04y 3.2); the margin is for documents nothing has checked.
const SHAPE_DEPTH: usize = 8;

/// Most bytes all the deep copies of one run may add up to.
const MAX_RUN_COPY_BYTES: usize = 16 * MAX_READ_COPY_CHARGE_BYTES;

/// The two cumulative copy meters of a run (module text); the per-step one is the
/// evaluator's own.
#[derive(Default)]
struct RunCopies {
    copied: usize,
    retained: usize,
}

impl RunCopies {
    /// Account for a finished step that made `step_copied` bytes of copies and is
    /// about to keep `next`.  `false` when either meter is over.
    fn keep(&mut self, step_copied: usize, next: &EvalValue) -> bool {
        self.copied = self.copied.saturating_add(step_copied);
        let room = MAX_READ_COPY_CHARGE_BYTES.saturating_sub(self.retained);
        match read_copy_footprint(next, 0, room) {
            Ok(bytes) => self.retained = self.retained.saturating_add(bytes),
            Err(_) => return false,
        }
        self.copied <= MAX_RUN_COPY_BYTES
    }
}

fn eval_error(message: String, span: (usize, usize)) -> CodegenError {
    CodegenError {
        code: DiagnosticCode::W0702,
        kind: CodegenErrorKind::EvaluationError(message),
        span,
    }
}

/// A checker refusal as the evaluator reports it.
fn not_checked(e: CheckerError) -> CodegenError {
    let code = match e.code {
        CheckCode::W0814 => DiagnosticCode::W0814,
        CheckCode::W0815 => DiagnosticCode::W0815,
        CheckCode::W0816 => DiagnosticCode::W0816,
        CheckCode::W0817 => DiagnosticCode::W0817,
        CheckCode::W0602 => DiagnosticCode::W0602,
        CheckCode::W0809 => DiagnosticCode::W0809,
        // The codegen codes have no twin for a type error; the text names it.
        _ => DiagnosticCode::W0702,
    };
    CodegenError {
        code,
        kind: CodegenErrorKind::MachineNotChecked(e.to_string()),
        span: e.span,
    }
}

/// May `new` stand where `old` stood?  The checker has already typed every `set`
/// (W0301); this repeats the test on values, so that an unchecked or hand-built
/// document cannot put a `Bool` into a `Bits<4>` field.
///
/// ```text
///   Bool / Bool             yes          Bits<4> / Bits<4>     yes
///   Bits<4> / Bits<5>       no           record R / record Q   no
///   Nat / Int               yes          (a, b) / (a, b, c)    no
/// ```
fn same_shape(old: &EvalValue, new: &EvalValue, depth: usize) -> bool {
    let all = |a: &[EvalValue], b: &[EvalValue]| {
        a.len() == b.len()
            && (depth == 0 || a.iter().zip(b).all(|(x, y)| same_shape(x, y, depth - 1)))
    };
    match (old, new) {
        (EvalValue::Bits { width: a, .. }, EvalValue::Bits { width: b, .. }) => a == b,
        (EvalValue::Int(_) | EvalValue::Nat(_), EvalValue::Int(_) | EvalValue::Nat(_)) => true,
        (EvalValue::Fixed(a, _), EvalValue::Fixed(b, _)) => a == b,
        (EvalValue::Tuple(a), EvalValue::Tuple(b)) => all(a, b),
        (
            EvalValue::Con {
                ty: t1,
                record: r1,
                fields: a,
                ..
            },
            EvalValue::Con {
                ty: t2,
                record: r2,
                fields: b,
                ..
            },
        ) => t1 == t2 && r1 == r2 && (!r1 || all(a, b)),
        _ => std::mem::discriminant(old) == std::mem::discriminant(new),
    }
}

impl<'a> Evaluator<'a> {
    /// The three gates every fallible call passes before doing any work: the lane
    /// (VER04w 9.1), the profile of the machine declarations (W0814), and, for a
    /// document that declares one, the checker.  A document without a `machine`
    /// or `refines` is evaluated unchecked, exactly as before.
    pub(super) fn gate(&mut self) -> Result<(), CodegenError> {
        if let Some(refusal) = self.refusal {
            return Err(refusal.into());
        }
        if let Some(misplaced) = &self.misplaced {
            return Err(misplaced.clone());
        }
        if self.machine_doc.is_some() {
            self.checked_machines()?;
        }
        Ok(())
    }

    /// The same evaluator, checking a `machine` document under `limits` (VER04y 9) in place
    /// of the defaults. A caller that checked the document under raised limits (`steps` 5 to
    /// 8) gives the evaluator the same ones.
    pub fn with_machine_limits(mut self, limits: MachineLimits) -> Self {
        self.machine_limits = limits;
        self.machines = None;
        self
    }

    /// The document's machines, from the checker, computed at most once.
    fn checked_machines(&mut self) -> Result<&Machines, CodegenError> {
        let Some(file) = self.machine_doc else {
            return Err(eval_error(
                "the document declares no machine".into(),
                (0, 0),
            ));
        };
        let limits = self.machine_limits;
        let verdict = self.machines.get_or_insert_with(|| {
            check_hardware_with_machine_limits(file, CheckerLimits::default(), limits)
                .map(|module| Arc::new(module.machines))
                .map_err(not_checked)
        });
        match verdict {
            Ok(machines) => Ok(machines),
            Err(e) => Err(e.clone()),
        }
    }

    /// The machine called `name`, once the gates have passed.
    fn machine(&mut self, name: &str) -> Result<CheckedMachine, CodegenError> {
        self.gate()?;
        let found = if self.machine_doc.is_some() {
            self.checked_machines()?.get(name).cloned()
        } else {
            None
        };
        found.ok_or_else(|| {
            let shown: String = name.chars().take(NAME_ECHO_CHARS).collect();
            eval_error(format!("no machine named {shown:?}"), (0, 0))
        })
    }

    /// Is `value` a value of the flat-able type `ty`?  The walk follows the **type**,
    /// which the checker bounds to four levels and 1,024 leaf bits, so a value
    /// nested a million deep is refused at its first wrong level and never walked.
    /// Each node visited costs one work unit.
    ///
    /// On failure the error is the path to the first component that does not fit.
    fn conform(
        &mut self,
        machine: &CheckedMachine,
        ty: &Type,
        value: &EvalValue,
    ) -> Result<Result<(), String>, CodegenError> {
        self.charge_work(1, machine.span)?;
        let wrong = || Ok(Err(format!(" is not a {}", ty.display_name())));
        // The components to descend into, each with its key and type.
        let parts: Vec<(String, &Type, &EvalValue)> = match (ty, value) {
            (Type::Bool, EvalValue::Bool(_)) => return Ok(Ok(())),
            (Type::Bits(n), EvalValue::Bits { width, value: v }) => {
                let canonical = width == n && canonical_bits(*width, *v).is_some();
                return if canonical { Ok(Ok(())) } else { wrong() };
            }
            (Type::Tuple(types), EvalValue::Tuple(items)) if types.len() == items.len() => types
                .iter()
                .zip(items)
                .enumerate()
                .map(|(i, (t, v))| (i.to_string(), t, v))
                .collect(),
            (
                Type::Adt(name),
                EvalValue::Con {
                    ty: vty,
                    index: 0,
                    ctor,
                    record: true,
                    fields,
                },
            ) if vty == name && ctor == name => match machine.records.get(name) {
                Some(decl) if decl.len() == fields.len() => decl
                    .iter()
                    .zip(fields)
                    .map(|((key, t), v)| (key.clone(), t, v))
                    .collect(),
                _ => return wrong(),
            },
            _ => return wrong(),
        };
        for (key, t, v) in parts {
            if let Err(rest) = self.conform(machine, t, v)? {
                return Ok(Err(format!(".{key}{rest}")));
            }
        }
        Ok(Ok(()))
    }

    /// [`Evaluator::conform`] as a diagnostic naming `what` (`state`, `inputs[3]`).
    fn require(
        &mut self,
        machine: &CheckedMachine,
        ty: &Type,
        value: &EvalValue,
        what: impl FnOnce() -> String,
    ) -> Result<(), CodegenError> {
        self.conform(machine, ty, value)?
            .map_err(|path| eval_error(format!("{}{path}", what()), machine.span))
    }

    /// Call the model `name` on values that already exist.  It charges what the
    /// expression `name(a, b)` charges over bound `a` and `b`: one for the call,
    /// one per argument with its copy, then the body one level deeper.
    fn call_model(
        &mut self,
        name: &str,
        args: &[&EvalValue],
        span: (usize, usize),
    ) -> Result<EvalValue, CodegenError> {
        let model = self
            .models
            .get(name)
            .copied()
            .filter(|m| m.params.len() == args.len());
        let Some((model, body)) = model.and_then(|m| Some((m, m.body.as_ref()?))) else {
            return Err(eval_error(format!("model {name} cannot be called"), span));
        };
        self.charge_work(1, span)?;
        self.enter_scope(span)?;
        let result = self.run_body(model, body, args, span);
        self.leave_scope();
        result
    }

    fn run_body(
        &mut self,
        model: &'a ModelDecl<'a>,
        body: &'a Expression<'a>,
        args: &[&EvalValue],
        span: (usize, usize),
    ) -> Result<EvalValue, CodegenError> {
        let mut env = HashMap::new();
        for (param, value) in model.params.iter().zip(args) {
            self.charge_work(1, span)?;
            self.enter_scope(span)?;
            let copy = self.copy_value(value, span);
            self.leave_scope();
            env.insert(param.name, copy?);
        }
        self.eval(body, &env)
    }

    /// VER04y 3.7: apply `machine`'s `step` once per element of `inputs`, starting
    /// at `state`, and return the state after each step (so the result has
    /// `inputs.len()` elements and does not repeat `state`).
    ///
    /// Needs a hardware-lane evaluator ([`Evaluator::new_hardware`]) over a
    /// `profile machine` document that passes the checker with its default limits.
    /// The meters are reset on entry and cover the whole run; see the module text
    /// for the refusals.
    pub fn run_machine(
        &mut self,
        machine: &str,
        state: &EvalValue,
        inputs: &[EvalValue],
    ) -> Result<Vec<EvalValue>, CodegenError> {
        let m = self.machine(machine)?;
        self.reset_work();
        // Every step costs work, so a longer trace could never finish: say so now,
        // before walking it.
        if inputs.len() > self.limits.max_work {
            return Err(CodegenError {
                code: DiagnosticCode::W0703,
                kind: CodegenErrorKind::WorkBudgetExceeded,
                span: m.span,
            });
        }
        self.require(&m, &m.state, state, || "state".to_string())?;
        for (i, input) in inputs.iter().enumerate() {
            self.require(&m, &m.inputs, input, || format!("inputs[{i}]"))?;
        }
        // No capacity from the caller's number: the vector grows as steps succeed.
        let mut states: Vec<EvalValue> = Vec::new();
        let mut copies = RunCopies::default();
        for input in inputs {
            // Copies inside a step die with it, so each step starts afresh.
            self.read_copy = 0;
            let current = states.last().unwrap_or(state);
            let next = self.call_model(&m.step, &[current, input], m.span)?;
            if !copies.keep(self.read_copy, &next) {
                return Err(self.read_copy_error(ReadCopyFootprintError::OverBudget, m.span));
            }
            states.push(next);
        }
        Ok(states)
    }

    /// VER04y 4.2: does `state` satisfy `machine`'s `init` predicate?  One
    /// evaluation instance, gated and checked like [`Evaluator::run_machine`].
    pub fn machine_init_holds(
        &mut self,
        machine: &str,
        state: &EvalValue,
    ) -> Result<bool, CodegenError> {
        let m = self.machine(machine)?;
        self.reset_work();
        self.require(&m, &m.state, state, || "state".to_string())?;
        self.call_model(&m.init, &[state], m.span)?
            .as_bool()
            .ok_or_else(|| eval_error(format!("model {} is not a Bool", m.init), m.span))
    }

    /// `set<f>(r, e)` (VER04y 3.5): `r` with the field, or tuple component, `f`
    /// replaced by `e`.  `args` are the already evaluated `r` and `e`; `r` is
    /// owned, so it is updated in place, and then pays what building it again
    /// would pay, so `set` is never cheaper for the meter than construction.
    ///
    /// ```text
    ///   r = Acc(acc: 3, cy: T)     set<acc>(r, 7)  =  Acc(7, T)
    ///   t = (3, T)                 set<1>(t, F)    =  (3, F)
    /// ```
    pub(super) fn eval_set(
        &mut self,
        widths: &[Width<'a>],
        mut args: Vec<EvalValue>,
        span: (usize, usize),
    ) -> Result<EvalValue, CodegenError> {
        let bad = |msg: &str| eval_error(format!("set: {msg}"), span);
        let [key] = widths else {
            return Err(bad("needs one static argument, a field or an index"));
        };
        let (Some(value), Some(mut base), true) = (args.pop(), args.pop(), args.is_empty()) else {
            return Err(bad("expects 2 args"));
        };
        let slot = match (&mut base, key) {
            (EvalValue::Tuple(items), Width::Literal(i)) => {
                usize::try_from(*i).ok().and_then(|i| items.get_mut(i))
            }
            (
                EvalValue::Con {
                    ty,
                    index,
                    fields,
                    record: true,
                    ..
                },
                Width::Named(f),
            ) => self
                .adts
                .get(ty.as_str())
                .and_then(|cs| cs.get(*index))
                .and_then(|(_, names)| names.iter().position(|n| n == f))
                .and_then(|pos| fields.get_mut(pos)),
            _ => None,
        };
        let Some(slot) = slot else {
            return Err(bad("no such field or component"));
        };
        if !same_shape(slot, &value, SHAPE_DEPTH) {
            return Err(bad("the value does not have the field's type"));
        }
        *slot = value;
        let (data, parts) = match &base {
            EvalValue::Con {
                ty, ctor, fields, ..
            } => (
                names_size(ty, ctor).saturating_add(dsize_items(fields)),
                fields.len(),
            ),
            EvalValue::Tuple(items) => (dsize_items(items), items.len()),
            _ => return Err(bad("no such field or component")),
        };
        self.charge_data_v1(|| data, span)?;
        self.charge_work(1 + parts, span)?;
        self.bounded(base, span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_meters_refuse_at_their_caps() {
        let small = EvalValue::Bool(true);
        let mut copies = RunCopies::default();
        // The total of the steps' copies may reach the cap, not pass it.
        assert!(copies.keep(MAX_RUN_COPY_BYTES, &small));
        assert!(!copies.keep(1, &small));
        // The kept states may fill their 64 MiB and no more.
        let mut copies = RunCopies {
            copied: 0,
            retained: MAX_READ_COPY_CHARGE_BYTES - READ_COPY_NODE_BYTES,
        };
        assert!(copies.keep(0, &small));
        assert!(!copies.keep(0, &small));
    }
}
