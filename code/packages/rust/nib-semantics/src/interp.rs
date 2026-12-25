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
//! Expressions are evaluated with an explicit job stack, so their nesting costs
//! no host stack.  `run` starts at `main`, whose call depth the checker proves
//! is at most 2 (E16), so at most 3 function frames are live.  `call` can start
//! anywhere, so it refuses a function whose call chain is deeper than 2.
//! Remaining recursion (nested blocks, and those at most 3 frames) is bounded
//! by the parser's nesting limit.

use std::collections::BTreeMap;

use crate::ast::*;
use crate::check::TypedProgram;

/// The default step budget: 10^9 (N16).
pub const DEFAULT_FUEL: u64 = 1_000_000_000;

/// The most call edges below any function a program may start (N10, E16).
const MAX_CALL_DEPTH: usize = 2;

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

/// One observable port operation (NIB00 N18), in program order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortEvent {
    /// `port_write(port, value)`.
    RomWrite { port: u8, value: u8 },
    /// `ram_port_write(port, value)`.
    RamWrite { port: u8, value: u8 },
    /// `port_read(port)` and the value it returned.
    Read { port: u8, value: u8 },
}

/// The most port events a run records.  A program can loop for up to the
/// whole step budget, so an unbounded log could exhaust memory; past this the
/// run is reported as [`Outcome::OutOfFuel`] (no verdict).
pub const MAX_PORT_EVENTS: usize = 1 << 20;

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
    /// Pending expression jobs and finished sub-results (see `eval_maybe_void`).
    jobs: Vec<Job>,
    vals: Vec<Value>,
    /// ROM port latches of the loop-back environment (N18): a read returns the
    /// value last written, 0 before any write.
    latches: [u8; 16],
    /// The port event log `P`.
    events: Vec<PortEvent>,
}

/// Run `program`: initialise statics, run `main`, report `(r, S)`.
pub fn run(program: &TypedProgram, fuel: u64) -> Outcome {
    run_with_ports(program, fuel).0
}

/// [`run`], also returning the port event log `P` (NIB00 N18), in the
/// loop-back environment.  The log is empty unless the outcome is
/// [`Outcome::Finished`].
pub fn run_with_ports(program: &TypedProgram, fuel: u64) -> (Outcome, Vec<PortEvent>) {
    let mut m = Machine::new(program, fuel);
    if m.init_globals().is_err() {
        return (Outcome::OutOfFuel, Vec::new());
    }
    match m.call_fn(program.main, Vec::new()) {
        Err(Halt) => (Outcome::OutOfFuel, Vec::new()),
        Ok(v) => {
            let outcome = Outcome::Finished {
                // N11: a void `main` returns 0 to the harness.
                r: v.unwrap_or(Value::unchecked(Ty::U8, 0)),
                statics: m.statics(),
            };
            (outcome, m.events)
        }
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
    // `Value`'s fields are public, so a caller can build `u4` 200; refuse it
    // here rather than let an operator see a value outside its type.
    if args.iter().any(|a| a.n > a.ty.max()) {
        return CallOutcome::BadCall(format!(
            "an argument of `{name}` is out of range for its type"
        ));
    }
    // A function outside the part of the program `main` can reach may start a
    // call chain of any length (up to the function limit); `run` is protected
    // by E16, `call` by this check.
    if program.depths[fi] > MAX_CALL_DEPTH {
        return CallOutcome::BadCall(format!(
            "`{name}` starts a call chain of {} edges; the limit is {MAX_CALL_DEPTH}",
            program.depths[fi]
        ));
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
            jobs: Vec::new(),
            vals: Vec::new(),
            latches: [0; 16],
            events: Vec::new(),
        }
    }

    /// Perform one port operation; the arguments are on `vals`, the selector
    /// first.  A full log ends the run like an exhausted budget.
    fn port_op(&mut self, op: PortOp) -> Result<(), Halt> {
        if self.events.len() >= MAX_PORT_EVENTS {
            return Err(Halt);
        }
        let value = match op {
            PortOp::Read => None,
            PortOp::Write | PortOp::RamWrite => Some(self.pop_val().n),
        };
        // The checker proved the selector is in range.
        let port = self.pop_val().n;
        match (op, value) {
            (PortOp::Write, Some(value)) => {
                self.latches[usize::from(port & 0xF)] = value;
                self.events.push(PortEvent::RomWrite { port, value });
            }
            (PortOp::RamWrite, Some(value)) => {
                self.events.push(PortEvent::RamWrite { port, value });
            }
            _ => {
                let value = self.latches[usize::from(port & 0xF)];
                self.events.push(PortEvent::Read { port, value });
                self.vals.push(Value::unchecked(Ty::U4, value));
            }
        }
        Ok(())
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
        for g in &self.p.globals {
            let v = self.eval(g.init, &mut [])?;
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

    fn exec_block(&mut self, stmts: &'p [Stmt], frame: &mut [Value]) -> Result<Flow, Halt> {
        for s in stmts {
            if let Flow::Return(v) = self.exec_stmt(s, frame)? {
                return Ok(Flow::Return(v));
            }
        }
        Ok(Flow::Next)
    }

    /// One statement.  Only dispatches (see `check_stmt` in `check.rs`: small
    /// frames on the recursive path matter in a debug build).
    fn exec_stmt(&mut self, s: &'p Stmt, frame: &mut [Value]) -> Result<Flow, Halt> {
        self.tick()?;
        match s {
            Stmt::Let { init, slot, .. } => {
                let v = self.eval(*init, frame)?;
                frame[*slot as usize] = v;
                Ok(Flow::Next)
            }
            Stmt::Assign { value, var, .. } => self.exec_assign(*value, *var, frame),
            Stmt::Return { value } => {
                let v = self.eval(*value, frame)?;
                Ok(Flow::Return(Some(v)))
            }
            Stmt::Expr { value } => {
                self.eval_maybe_void(*value, frame)?;
                Ok(Flow::Next)
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => self.exec_if(*cond, then_block, else_block.as_deref(), frame),
            Stmt::For {
                ty,
                lo,
                hi,
                slot,
                body,
                ..
            } => self.exec_for(*ty, [*lo, *hi], *slot, body, frame),
        }
    }

    fn exec_assign(&mut self, value: ExprId, var: Var, frame: &mut [Value]) -> Result<Flow, Halt> {
        // `e` is evaluated, then stored (N6).
        let v = self.eval(value, frame)?;
        match var {
            Var::Local(s) => frame[s as usize] = v,
            Var::Global(g) => self.globals[g as usize] = v,
            Var::Unresolved => unreachable!("the checker resolves every assignment"),
        }
        Ok(Flow::Next)
    }

    fn exec_if(
        &mut self,
        cond: ExprId,
        then_block: &'p [Stmt],
        else_block: Option<&'p [Stmt]>,
        frame: &mut [Value],
    ) -> Result<Flow, Halt> {
        let c = self.eval(cond, frame)?;
        if c.n == 1 {
            self.exec_block(then_block, frame)
        } else if let Some(eb) = else_block {
            self.exec_block(eb, frame)
        } else {
            Ok(Flow::Next)
        }
    }

    fn exec_for(
        &mut self,
        ty: Ty,
        bounds: [ExprId; 2],
        slot: u32,
        body: &'p [Stmt],
        frame: &mut [Value],
    ) -> Result<Flow, Halt> {
        // N8: both bounds are constant; `lo` then `hi` are evaluated once,
        // before the first iteration.  The range is half-open and empty when
        // hi <= lo.  Counting in u16 cannot overflow because hi <= 255.
        let lo = u16::from(self.eval(bounds[0], frame)?.n);
        let hi = u16::from(self.eval(bounds[1], frame)?.n);
        let mut i = lo;
        while i < hi {
            self.tick()?; // the loop statement's test, once per iteration
            frame[slot as usize] = Value::unchecked(ty, i as u8);
            if let Flow::Return(v) = self.exec_block(body, frame)? {
                return Ok(Flow::Return(v));
            }
            i += 1;
        }
        Ok(Flow::Next)
    }

    // ---- expressions ---------------------------------------------------

    /// Evaluate an expression that has a value.
    fn eval(&mut self, id: ExprId, frame: &mut [Value]) -> Result<Value, Halt> {
        match self.eval_maybe_void(id, frame)? {
            Some(v) => Ok(v),
            None => unreachable!("the checker refuses a void call used as a value (E23)"),
        }
    }

    /// Evaluate an expression; a void call gives `None`.
    ///
    /// ## An explicit job stack, not recursion
    ///
    /// Expressions are evaluated with two machine-owned stacks: `jobs` (what
    /// is left to do) and `vals` (finished sub-results).  The host stack cost
    /// of evaluation therefore does not grow with the nesting or length of the
    /// expression, which is what keeps a worst-case nest inside a small stack
    /// (the recursive version overflowed 2 MiB in a debug build).  Nested
    /// evaluation (an argument's call runs a function body, which evaluates its
    /// own expressions) reuses the same stacks above a recorded base.
    ///
    /// Order of evaluation is left to right everywhere (N6): a binary node
    /// schedules `Apply` first, then its right operand, then its left operand,
    /// so the left runs first and its value is on `vals` before the right one
    /// starts.  Arguments are scheduled last-first so they run first-to-last.
    fn eval_maybe_void(&mut self, id: ExprId, frame: &mut [Value]) -> Result<Option<Value>, Halt> {
        let p = self.p;
        let (job_base, val_base) = (self.jobs.len(), self.vals.len());
        self.jobs.push(Job::Eval(id));
        while self.jobs.len() > job_base {
            let Some(job) = self.jobs.pop() else { break };
            match job {
                Job::Eval(id) => {
                    self.tick()?;
                    let e = &p.exprs[id as usize];
                    match &e.kind {
                        // The checker proved the token fits its type.
                        ExprKind::Int(n) => {
                            let ty = e.ty.unwrap_or(Ty::U8);
                            self.vals.push(Value::unchecked(ty, *n as u8));
                        }
                        ExprKind::Bool(b) => self.vals.push(Value::boolean(*b)),
                        ExprKind::Name { var, .. } => {
                            let v = match var {
                                Var::Local(s) => frame[*s as usize],
                                Var::Global(g) => self.globals[*g as usize],
                                Var::Unresolved => {
                                    unreachable!("the checker resolves every name")
                                }
                            };
                            self.vals.push(v);
                        }
                        ExprKind::Call { args, .. } => {
                            self.jobs.push(Job::Call(id));
                            for a in args.iter().rev() {
                                self.jobs.push(Job::Eval(*a));
                            }
                        }
                        ExprKind::Not(x) => {
                            self.jobs.push(Job::Not);
                            self.jobs.push(Job::Eval(*x));
                        }
                        ExprKind::BitNot(x) => {
                            self.jobs.push(Job::BitNot);
                            self.jobs.push(Job::Eval(*x));
                        }
                        // `&&` and `||` evaluate the right operand only if the
                        // left does not decide (N5).
                        ExprKind::Bin(op @ (BinOp::LogAnd | BinOp::LogOr), l, r) => {
                            self.jobs.push(Job::Short(*op, *r));
                            self.jobs.push(Job::Eval(*l));
                        }
                        ExprKind::Bin(op, l, r) => {
                            self.jobs.push(Job::Apply(*op));
                            self.jobs.push(Job::Eval(*r));
                            self.jobs.push(Job::Eval(*l));
                        }
                    }
                }
                Job::Apply(op) => {
                    let (b, a) = (self.pop_val(), self.pop_val());
                    self.vals.push(apply(op, a, b));
                }
                Job::Short(op, r) => {
                    let a = self.pop_val();
                    let decided = match op {
                        BinOp::LogAnd => a.n == 0,
                        _ => a.n == 1,
                    };
                    if decided {
                        self.vals.push(a);
                    } else {
                        self.jobs.push(Job::Eval(r));
                    }
                }
                Job::Not => {
                    let v = self.pop_val();
                    self.vals.push(Value::boolean(v.n == 0));
                }
                Job::BitNot => {
                    // ~a = (M-1) - a: every one of the N bits flipped (N4).
                    let v = self.pop_val();
                    self.vals.push(Value::unchecked(v.ty, v.ty.max() - v.n));
                }
                Job::Call(id) => {
                    let ExprKind::Call { args, callee, .. } = &p.exprs[id as usize].kind else {
                        unreachable!("Job::Call is only scheduled for calls")
                    };
                    // Arguments are already evaluated, first to last, each
                    // fixed at the moment it was evaluated (N6).
                    // N17 (14a): a built-in is evaluated in place.  Its one
                    // argument was already checked by the checker to have the
                    // parameter type, so the result is in range.
                    if let Some(port) = PortOp::from_callee(*callee) {
                        self.port_op(port)?;
                        continue;
                    }
                    if let Some(b) = Builtin::from_callee(*callee) {
                        let x = self.pop_val();
                        self.vals.push(Value::unchecked(b.ret(), b.apply(x.n)));
                        continue;
                    }
                    let at = self.vals.len() - args.len();
                    let vals = self.vals.split_off(at);
                    if let Some(v) = self.call_fn(*callee as usize, vals)? {
                        self.vals.push(v);
                    }
                }
            }
        }
        // A void call leaves nothing above the base.
        Ok(if self.vals.len() > val_base {
            self.vals.pop()
        } else {
            None
        })
    }

    fn pop_val(&mut self) -> Value {
        self.vals
            .pop()
            .expect("the job stack keeps operands in step")
    }
}

/// One unit of pending work for the expression evaluator.
enum Job {
    /// Evaluate an expression node.
    Eval(ExprId),
    /// Pop two values, apply a non-short-circuit operator, push the result.
    Apply(BinOp),
    /// After the left operand of `&&` / `||`: keep it, or evaluate the right.
    Short(BinOp, ExprId),
    Not,
    BitNot,
    /// Pop the evaluated arguments of a call node, run the callee.
    Call(ExprId),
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
