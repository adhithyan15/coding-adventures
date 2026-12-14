//! The reference interpreter: NIB00 sections N2 to N11 and the fuel of N16.
//!
//! It walks the typed AST produced by `check` and shares no code with any
//! compiler, the IIR, or the VM.  Every operation below is written out from the
//! definition in the spec, with the formula in a comment, so it can be read
//! against N2 to N5 line by line.
//!
//! ## Values
//!
//! A [`Value`] is a type and a number.  The checker guarantees every value is in
//! range for its type (`u4` 0 to 15, `bcd` 0 to 9, `bool` 0 or 1), and every
//! operation here preserves that, so a `bcd` can never escape as 10 to 15.
//!
//! ## Fuel (N16)
//!
//! One *step* is counted for every statement started, every expression node
//! evaluated and every loop iteration.  When the count passes the budget the run
//! stops with [`Outcome::OutOfFuel`], which is a harness verdict, not a result.
//!
//! ## Stack safety
//!
//! Call depth is at most 3 (the checker proves it).  Operator chains are
//! evaluated by following the left spine in a loop.  Remaining recursion is
//! bounded by the parser's nesting limit.

use std::collections::BTreeMap;

use crate::ast::*;
use crate::check::TypedProgram;

/// The default step budget: 10^9 (N16).
pub const DEFAULT_FUEL: u64 = 1_000_000_000;

/// A typed Nib value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Value {
    /// The static type of the value.
    pub ty: Ty,
    /// The number: 0 to 15 for `u4`, 0 to 255 for `u8`, 0 to 9 for `bcd`,
    /// 0 or 1 for `bool`.
    pub n: u8,
}

impl Value {
    /// Make a value, or `None` if `n` is out of range for `ty`.
    pub fn new(ty: Ty, n: u8) -> Option<Value> {
        if n <= ty.max() {
            Some(Value { ty, n })
        } else {
            None
        }
    }

    fn unchecked(ty: Ty, n: u8) -> Value {
        debug_assert!(n <= ty.max());
        Value { ty, n }
    }

    fn boolean(b: bool) -> Value {
        Value::unchecked(Ty::Bool, u8::from(b))
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.ty {
            Ty::Bool => write!(f, "{}", self.n == 1),
            t => write!(f, "{}:{}", self.n, t.name()),
        }
    }
}

/// The result of running a program (N11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `main` returned.  `r` is its value (a void `main` gives `u8` 0) and
    /// `statics` is the final value of every static, by name.
    Finished {
        r: Value,
        statics: BTreeMap<String, Value>,
    },
    /// The step budget ran out.  Not a language error and not a result (N16).
    OutOfFuel,
}

/// The result of calling one function directly (for kernel cross-checks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallOutcome {
    /// The function returned (`None` for a void function).
    Returned {
        value: Option<Value>,
        statics: BTreeMap<String, Value>,
    },
    /// The step budget ran out.
    OutOfFuel,
    /// No such function, or the arguments do not match its signature.
    BadCall(String),
}

/// Marker error: the step budget is exhausted.
struct Halt;

/// How a statement finished.
enum Flow {
    Next,
    Return(Option<Value>),
}

struct Machine<'p> {
    p: &'p TypedProgram,
    steps: u64,
    fuel: u64,
    globals: Vec<Value>,
}

/// Run `program`: initialise statics, run `main`, report `(r, S)`.
pub fn run(program: &TypedProgram, fuel: u64) -> Outcome {
    let mut m = Machine::new(program, fuel);
    if m.init_globals().is_err() {
        return Outcome::OutOfFuel;
    }
    match m.call_fn(program.main, Vec::new()) {
        Err(Halt) => Outcome::OutOfFuel,
        Ok(v) => Outcome::Finished {
            // N11: a void `main` returns 0 to the harness.
            r: v.unwrap_or(Value::unchecked(Ty::U8, 0)),
            statics: m.statics(),
        },
    }
}

/// Run `program` with the default budget of 10^9 steps.
pub fn run_default(program: &TypedProgram) -> Outcome {
    run(program, DEFAULT_FUEL)
}

/// Call the function `name` with `args` after initialising the statics.
///
/// This is not part of NIB00; it exists so the operator kernel can be
/// enumerated over all 65,536 `u8` pairs without compiling 65,536 programs.
pub fn call(program: &TypedProgram, name: &str, args: &[Value], fuel: u64) -> CallOutcome {
    let Some(fi) = program.fns.iter().position(|f| f.name == name) else {
        return CallOutcome::BadCall(format!("no function `{name}`"));
    };
    let f = &program.fns[fi];
    if f.params.len() != args.len() || f.params.iter().zip(args).any(|(p, a)| p.ty != a.ty) {
        return CallOutcome::BadCall(format!("arguments do not match `{name}`"));
    }
    let mut m = Machine::new(program, fuel);
    if m.init_globals().is_err() {
        return CallOutcome::OutOfFuel;
    }
    match m.call_fn(fi, args.to_vec()) {
        Err(Halt) => CallOutcome::OutOfFuel,
        Ok(value) => CallOutcome::Returned {
            value,
            statics: m.statics(),
        },
    }
}

impl<'p> Machine<'p> {
    fn new(p: &'p TypedProgram, fuel: u64) -> Machine<'p> {
        Machine {
            p,
            steps: 0,
            fuel,
            globals: Vec::new(),
        }
    }

    fn tick(&mut self) -> Result<(), Halt> {
        self.steps += 1;
        if self.steps > self.fuel {
            Err(Halt)
        } else {
            Ok(())
        }
    }

    /// N9: initialise every const and static, in declaration order, each with
    /// its declared width.  Initialisers are constant expressions, so they use
    /// no locals and no calls.
    fn init_globals(&mut self) -> Result<(), Halt> {
        let mut frame: Vec<Value> = Vec::new();
        for g in &self.p.globals {
            let v = self.eval(g.init, &mut frame)?;
            self.globals.push(v);
        }
        Ok(())
    }

    fn statics(&self) -> BTreeMap<String, Value> {
        self.p
            .globals
            .iter()
            .zip(&self.globals)
            .filter(|(g, _)| !g.is_const)
            .map(|(g, v)| (g.name.clone(), *v))
            .collect()
    }

    // ---- calls and statements ------------------------------------------

    fn call_fn(&mut self, fi: usize, args: Vec<Value>) -> Result<Option<Value>, Halt> {
        let f = &self.p.fns[fi];
        // Parameters are the first slots; the rest start as a placeholder that
        // is always overwritten by `let` / `for` before it is read (the
        // checker's scoping guarantees a slot is written before any read).
        let mut frame = vec![Value::unchecked(Ty::U8, 0); f.nslots as usize];
        for (slot, a) in frame.iter_mut().zip(args) {
            *slot = a;
        }
        match self.exec_block(&f.body, &mut frame)? {
            Flow::Return(v) => Ok(v),
            Flow::Next => Ok(None),
        }
    }

    fn exec_block(&mut self, stmts: &'p [Stmt], frame: &mut Vec<Value>) -> Result<Flow, Halt> {
        for s in stmts {
            if let Flow::Return(v) = self.exec_stmt(s, frame)? {
                return Ok(Flow::Return(v));
            }
        }
        Ok(Flow::Next)
    }

    fn exec_stmt(&mut self, s: &'p Stmt, frame: &mut Vec<Value>) -> Result<Flow, Halt> {
        self.tick()?;
        match s {
            Stmt::Let { init, slot, .. } => {
                let v = self.eval(*init, frame)?;
                frame[*slot as usize] = v;
            }
            Stmt::Assign { value, var, .. } => {
                // `e` is evaluated, then stored (N6).
                let v = self.eval(*value, frame)?;
                match var {
                    Var::Local(s) => frame[*s as usize] = v,
                    Var::Global(g) => self.globals[*g as usize] = v,
                    Var::Unresolved => unreachable!("the checker resolves every assignment"),
                }
            }
            Stmt::Return { value, .. } => {
                let v = self.eval(*value, frame)?;
                return Ok(Flow::Return(Some(v)));
            }
            Stmt::Expr { value, .. } => {
                self.eval_maybe_void(*value, frame)?;
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let c = self.eval(*cond, frame)?;
                if c.n == 1 {
                    return self.exec_block(then_block, frame);
                } else if let Some(eb) = else_block {
                    return self.exec_block(eb, frame);
                }
            }
            Stmt::For {
                ty,
                lo,
                hi,
                slot,
                body,
                ..
            } => {
                // N8: both bounds are constant; `lo` then `hi` are evaluated
                // once, before the first iteration.  The range is half-open and
                // empty when hi <= lo.  Counting in u16 cannot overflow because
                // hi <= 255.
                let lo = u16::from(self.eval(*lo, frame)?.n);
                let hi = u16::from(self.eval(*hi, frame)?.n);
                let mut i = lo;
                while i < hi {
                    self.tick()?; // the loop statement's test, once per iteration
                    frame[*slot as usize] = Value::unchecked(*ty, i as u8);
                    if let Flow::Return(v) = self.exec_block(body, frame)? {
                        return Ok(Flow::Return(v));
                    }
                    i += 1;
                }
            }
        }
        Ok(Flow::Next)
    }

    // ---- expressions ---------------------------------------------------

    /// Evaluate an expression that has a value.
    fn eval(&mut self, id: ExprId, frame: &mut Vec<Value>) -> Result<Value, Halt> {
        match self.eval_maybe_void(id, frame)? {
            Some(v) => Ok(v),
            None => unreachable!("the checker refuses a void call used as a value (E23)"),
        }
    }

    /// Evaluate an expression; a void call gives `None`.
    fn eval_maybe_void(
        &mut self,
        id: ExprId,
        frame: &mut Vec<Value>,
    ) -> Result<Option<Value>, Halt> {
        let p = self.p;
        let e = &p.exprs[id as usize];
        let ty = e.ty.unwrap_or(Ty::U8);
        match &e.kind {
            ExprKind::Int(n) => {
                self.tick()?;
                // The checker proved the token fits `ty`.
                Ok(Some(Value::unchecked(ty, *n as u8)))
            }
            ExprKind::Bool(b) => {
                self.tick()?;
                Ok(Some(Value::boolean(*b)))
            }
            ExprKind::Name { var, .. } => {
                self.tick()?;
                Ok(Some(match var {
                    Var::Local(s) => frame[*s as usize],
                    Var::Global(g) => self.globals[*g as usize],
                    Var::Unresolved => unreachable!("the checker resolves every name"),
                }))
            }
            ExprKind::Call { args, callee, .. } => {
                self.tick()?;
                // Arguments are evaluated first to last, each fixed at the
                // moment it is evaluated (N6), then the call runs.
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval(*a, frame)?);
                }
                self.call_fn(*callee as usize, vals)
            }
            ExprKind::Not(x) => {
                self.tick()?;
                let v = self.eval(*x, frame)?;
                Ok(Some(Value::boolean(v.n == 0)))
            }
            ExprKind::BitNot(x) => {
                self.tick()?;
                let v = self.eval(*x, frame)?;
                // ~a = (M-1) - a: every one of the N bits flipped (N4).
                Ok(Some(Value::unchecked(v.ty, v.ty.max() - v.n)))
            }
            ExprKind::Bin(..) => self.eval_chain(id, frame).map(Some),
        }
    }

    /// Evaluate a left-deep chain of binary operators with a loop.
    ///
    /// The leftmost operand is evaluated first and its value *read* before any
    /// right operand runs (N6).  `&&` and `||` skip their right operand when
    /// the left already decides (N5).
    fn eval_chain(&mut self, top: ExprId, frame: &mut Vec<Value>) -> Result<Value, Halt> {
        let p = self.p;
        let ExprKind::Bin(op, l, r) = p.exprs[top as usize].kind else {
            unreachable!("eval_chain is only called on binary nodes")
        };
        // Fast path (the common case): the left operand is not itself a binary
        // node, so there is no spine to collect and no allocation.
        if !matches!(p.exprs[l as usize].kind, ExprKind::Bin(..)) {
            let acc = self.eval(l, frame)?;
            self.tick()?;
            return self.step(op, acc, r, frame);
        }
        // Slow path: collect the left spine, then fold upwards.
        let mut spine: Vec<(BinOp, ExprId)> = vec![(op, r)];
        let mut cur = l;
        while let ExprKind::Bin(op, l, r) = p.exprs[cur as usize].kind {
            spine.push((op, r));
            cur = l;
        }
        let mut acc = self.eval(cur, frame)?;
        for &(op, r) in spine.iter().rev() {
            self.tick()?;
            acc = self.step(op, acc, r, frame)?;
        }
        Ok(acc)
    }

    /// One link of a chain: combine the already-evaluated left value `acc`
    /// with the right operand `r` under `op`.
    fn step(
        &mut self,
        op: BinOp,
        acc: Value,
        r: ExprId,
        frame: &mut Vec<Value>,
    ) -> Result<Value, Halt> {
        Ok(match op {
            // The right operand is not evaluated at all if the left decides.
            BinOp::LogAnd => {
                if acc.n == 0 {
                    acc
                } else {
                    self.eval(r, frame)?
                }
            }
            BinOp::LogOr => {
                if acc.n == 1 {
                    acc
                } else {
                    self.eval(r, frame)?
                }
            }
            _ => {
                let rhs = self.eval(r, frame)?;
                apply(op, acc, rhs)
            }
        })
    }
}

/// Apply a non-short-circuit binary operator to two values of one type.
///
/// Let N be the width (4 or 8) and M = 2^N (16 or 256).  For `bcd` the modulus
/// is 10 and the saturation point 9.  All arithmetic is done in `u16`, which
/// is wide enough for every intermediate (255 + 255 = 510).
fn apply(op: BinOp, a: Value, b: Value) -> Value {
    debug_assert_eq!(a.ty, b.ty, "the checker guarantees equal operand types");
    let ty = a.ty;
    let (x, y) = (u16::from(a.n), u16::from(b.n));
    let width: u16 = match ty {
        Ty::U4 | Ty::Bcd => 4,
        Ty::U8 => 8,
        Ty::Bool => 1,
    };
    let m: u16 = 1 << width; // M, the number of values of a u4/u8
    let ok = |n: u16| Value::unchecked(ty, n as u8);
    match op {
        BinOp::Add | BinOp::AddWrap => {
            if ty == Ty::Bcd {
                ok((x + y) % 10) // N3: decimal wrap, ADD then DAA, carry dropped
            } else {
                ok((x + y) % m) // N2: (a + b) mod M
            }
        }
        BinOp::Sub => ok((x + m - y) % m), // N2: (a - b) mod M, kept non-negative
        BinOp::AddSat => {
            let top = if ty == Ty::Bcd { 9 } else { m - 1 };
            ok((x + y).min(top)) // N2/N3: min(a + b, max)
        }
        BinOp::And => ok(x & y),
        BinOp::Or => ok(x | y),
        BinOp::Xor => ok(x ^ y),
        // N4: a count of N or more gives 0; the count is never reduced.
        BinOp::Shl => {
            if y >= width {
                ok(0)
            } else {
                ok((x << y) % m) // (a * 2^n) mod M
            }
        }
        BinOp::Shr => {
            if y >= width {
                ok(0)
            } else {
                ok(x >> y) // floor(a / 2^n)
            }
        }
        BinOp::Eq => Value::boolean(x == y),
        BinOp::Ne => Value::boolean(x != y),
        BinOp::Lt => Value::boolean(x < y),
        BinOp::Gt => Value::boolean(x > y),
        BinOp::Le => Value::boolean(x <= y),
        BinOp::Ge => Value::boolean(x >= y),
        BinOp::LogAnd | BinOp::LogOr => unreachable!("short-circuit operators are handled earlier"),
    }
}
