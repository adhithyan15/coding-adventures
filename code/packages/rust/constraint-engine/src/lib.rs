//! # `constraint-engine` — pluggable solver tactics.
//!
//! **LANG24 PR 24-C**.  The solver backend for the generic Constraint-VM.
//! Mirrors the Logic-VM's `logic-engine` layer exactly: pure algorithms,
//! no I/O, no VM state — just "here is a set of asserted predicates, is
//! there a model?".
//!
//! ## Architecture
//!
//! ```text
//! constraint-core   (predicate AST + normalisation)
//!       │
//! constraint-engine (this crate)
//!       │   ├─ sat_tactic  — boolean CDCL (the boolean backbone)
//!       │   ├─ lia_tactic  — Cooper's algorithm for linear integer arithmetic
//!       │   └─ Engine      — dispatches to the right tactic; Nelson-Oppen
//!       │                    combination for multi-theory queries
//!       │
//! constraint-vm     (instruction-stream executor; drives Engine)
//! ```
//!
//! ## Solver result
//!
//! Every query returns a [`SolverResult`]:
//!
//! | Variant | Meaning |
//! |---------|---------|
//! | `Sat(model)` | Satisfiable; the model maps each free variable to a value |
//! | `Unsat` | Unsatisfiable; no assignment satisfies all asserted predicates |
//! | `Unknown(reason)` | Solver gave up (timeout, incomplete tactic, quantifiers) |
//!
//! The three-way split maps directly to LANG23's three outcomes
//! (`PROVEN_SAFE`, `PROVEN_UNSAFE`, `unknown → runtime check`).
//!
//! ## Theories supported in v1
//!
//! | Logic | Tactic | Complete? |
//! |-------|--------|-----------|
//! | `QF_Bool` | SAT (CDCL) | Yes |
//! | `QF_LIA` | LIA (Cooper) | Yes |
//! | `QF_LRA` | LRA (not yet implemented) | No → Unknown |
//! | `QF_BV`, `QF_AUFLIA`, `LIA`, `ALL` | Future tactics | No → Unknown |
//!
//! ## Non-guarantees (caller responsibilities)
//!
//! - **Predicate depth.**  The engine recurses on the predicate AST.
//!   Callers must bound depth at the boundary (see `constraint-core`
//!   non-guarantees).
//! - **Solver timeouts.**  No internal timeout; `constraint-vm` is
//!   responsible for wrapping calls with OS-level timeouts if needed.
//! - **Quantifier completeness.**  Quantified predicates that reach the
//!   LIA tactic produce `Unknown`; the engine never diverges on them.

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

use std::collections::HashMap;

use constraint_core::{depth_of, infer_sort, Logic, Predicate, Sort, MAX_PREDICATE_DEPTH};

pub mod bv;
pub mod lia;
pub mod sat;

// ---------------------------------------------------------------------------
// Model — the satisfying assignment returned by a SAT result
// ---------------------------------------------------------------------------

/// A satisfying model: a mapping from each free variable to its value.
///
/// The model contains exactly the variables that were declared via
/// `DeclareVar` in the program scope at the time `CheckSat` was called.
/// Values are expressed as [`Value`] terms matching each variable's sort.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    assignments: HashMap<String, Value>,
}

impl Model {
    /// Construct an empty model.
    pub fn new() -> Self {
        Model { assignments: HashMap::new() }
    }

    /// Insert a variable assignment.
    pub fn insert(&mut self, name: impl Into<String>, value: Value) {
        self.assignments.insert(name.into(), value);
    }

    /// Retrieve the value for `name`, or `None` if absent.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.assignments.get(name)
    }

    /// Iterate over all assignments in the model.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.assignments.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Number of assignments in the model.
    pub fn len(&self) -> usize {
        self.assignments.len()
    }

    /// Whether the model is empty.
    pub fn is_empty(&self) -> bool {
        self.assignments.is_empty()
    }
}

impl Default for Model {
    fn default() -> Self {
        Model::new()
    }
}

// ---------------------------------------------------------------------------
// Value — a concrete assignment for one variable
// ---------------------------------------------------------------------------

/// A concrete value that can appear in a satisfying model.
///
/// Bool, Int, Real (as a rational) and, since VER10, bit-vectors. Array and
/// uninterpreted sorts produce `Unknown` until their tactics exist.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Boolean assignment.
    Bool(bool),
    /// Integer assignment.
    Int(i128),
    /// Rational assignment (for Real-sorted variables).
    Real(i128, i128), // (num, den) — always reduced by gcd
    /// Bit-vector assignment (for `BitVec(w)`-sorted variables): `w` bits,
    /// least significant first.
    BitVec(Vec<bool>),
}

impl Value {
    /// Return the integer value, or `None` if this is not an Int.
    pub fn as_int(&self) -> Option<i128> {
        if let Value::Int(n) = self {
            Some(*n)
        } else {
            None
        }
    }

    /// A bit-vector's value as an unsigned integer, or `None` if this is not
    /// a bit-vector or it is wider than 128 bits.
    pub fn as_bv_u128(&self) -> Option<u128> {
        match self {
            Value::BitVec(bits) if bits.len() <= 128 => {
                Some(bits.iter().enumerate().map(|(i, &b)| (b as u128) << i).sum())
            }
            _ => None,
        }
    }

    /// Return the boolean value, or `None` if this is not a Bool.
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Real(n, d) => {
                if *d == 1 {
                    write!(f, "{n}")
                } else {
                    write!(f, "{n}/{d}")
                }
            }
            // SMT-LIB binary literal, most significant bit first.
            Value::BitVec(bits) => {
                write!(f, "#b")?;
                bits.iter().rev().try_for_each(|&b| write!(f, "{}", b as u8))
            }
        }
    }
}

/// A `drat-check`-verified UNSAT proof artifact produced by [`Engine::check_sat_certified`].
///
/// Contains the exact DIMACS CNF encoding and textual DRAT proof that passed
/// the trusted [`drat_check`] kernel in-memory. Consumers (such as `warrant.cert`
/// compositional certificate sealers and cross-language SAT benchmark harnesses)
/// can hash or replay both artifacts directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsatCertificate {
    /// Textual DIMACS CNF formula (`p cnf <vars> <clauses>\n...`).
    pub dimacs_cnf: String,
    /// Textual DRAT refutation verified by `drat-check`.
    pub drat_proof: String,
}

impl UnsatCertificate {
    /// Independently re-verify this certificate with the `drat-check` trusted
    /// kernel under default limits, returning `(lemmas, rat_lemmas)`.
    pub fn verify_lemma_counts(&self) -> Result<(usize, usize), String> {
        drat_check::check(&self.dimacs_cnf, &self.drat_proof)
            .map(|acc| (acc.lemmas, acc.rat_lemmas))
            .map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------------------
// SolverResult
// ---------------------------------------------------------------------------

/// The outcome of a `CheckSat` query.
///
/// Three-way split mirrors SMT-LIB and LANG23's three proof outcomes.
#[derive(Debug, Clone, PartialEq)]
pub enum SolverResult {
    /// Satisfiable.  The model contains a witness assignment.
    Sat(Model),
    /// Unsatisfiable.  No assignment can satisfy the conjunction.
    Unsat,
    /// The engine could not determine satisfiability.  The `reason`
    /// string describes why (unsupported theory, quantifiers, timeout
    /// signalled by caller, etc.).
    Unknown(String),
}

impl SolverResult {
    /// Return `true` if this is `Sat`.
    pub fn is_sat(&self) -> bool {
        matches!(self, SolverResult::Sat(_))
    }

    /// Return `true` if this is `Unsat`.
    pub fn is_unsat(&self) -> bool {
        matches!(self, SolverResult::Unsat)
    }

    /// Return `true` if this is `Unknown`.
    pub fn is_unknown(&self) -> bool {
        matches!(self, SolverResult::Unknown(_))
    }

    /// Extract the model if `Sat`, otherwise `None`.
    pub fn model(&self) -> Option<&Model> {
        if let SolverResult::Sat(m) = self {
            Some(m)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// SortEnv — variable declarations visible to the engine
// ---------------------------------------------------------------------------

/// Variable declarations.  The engine needs to know each variable's sort
/// before it can assign a value.
pub type SortEnv = HashMap<String, Sort>;

// ---------------------------------------------------------------------------
// Engine — the top-level solver entry point
// ---------------------------------------------------------------------------

/// The top-level solver engine.
///
/// Created once per `constraint-vm` scope stack level; the VM clones /
/// re-initialises it on `PushScope` / `PopScope`.
///
/// ## Design — Nelson-Oppen combination (v1 subset)
///
/// The full Nelson-Oppen framework lets you combine any two decidable
/// theories by propagating equalities across a shared set of integer
/// variables.  In v1 we support two theories:
///
/// - **Bool** — variables declared with sort `Bool`.  Handled by
///   `sat::SatTactic`.
/// - **LIA** (linear integer arithmetic) — variables declared with sort
///   `Int`.  Handled by `lia::LiaTactic`.
///
/// For a multi-theory formula the engine:
/// 1. Sorts predicates into Bool-only vs Int/arithmetic.
/// 2. Calls the LIA tactic on the arithmetic subproblem.
/// 3. If LIA returns SAT, plugs the model into the Bool predicates and
///    calls the SAT tactic to verify consistency.
/// 4. If the Bool predicates were pure (no integer variables), the LIA
///    result alone is authoritative.
///
/// For formulae that mix theories beyond LIA + Bool (Real, BitVec,
/// Arrays, EUF, quantifiers) the engine returns `Unknown`.
pub struct Engine {
    /// Declared sorts for all variables in scope.
    sort_env: SortEnv,
    /// Currently asserted predicates (conjunction).
    assertions: Vec<Predicate>,
    /// Active logic; drives tactic selection.
    logic: Option<Logic>,
    /// Recorded when a variable is re-declared with a conflicting sort.
    sort_conflict: Option<String>,
}

impl Engine {
    /// Construct a fresh engine with no assertions.
    pub fn new() -> Self {
        Engine {
            sort_env: SortEnv::new(),
            assertions: Vec::new(),
            logic: None,
            sort_conflict: None,
        }
    }

    /// Declare a variable with the given sort.
    ///
    /// Re-declaring a variable with the *same* sort is idempotent; re-declaring
    /// it with a *different* sort records a sort conflict so subsequent
    /// [`Engine::check_sat`] calls return [`SolverResult::Unknown`] instead of
    /// silently overwriting the variable's sort.
    pub fn declare_var(&mut self, name: impl Into<String>, sort: Sort) {
        let name = name.into();
        if let Some(existing) = self.sort_env.get(&name) {
            if existing != &sort && self.sort_conflict.is_none() {
                self.sort_conflict = Some(format!(
                    "conflicting sort declarations for `{name}`: `{existing}` vs `{sort}`"
                ));
                return;
            }
        }
        self.sort_env.insert(name, sort);
    }

    /// Set the active logic (for tactic selection and early rejection).
    pub fn set_logic(&mut self, logic: Logic) {
        self.logic = Some(logic);
    }

    /// Add a predicate to the assertion set.
    pub fn assert(&mut self, pred: Predicate) {
        self.assertions.push(pred);
    }

    /// Remove all assertions (but keep variable declarations).
    pub fn reset_assertions(&mut self) {
        self.assertions.clear();
    }

    /// Remove all assertions *and* variable declarations.
    pub fn reset_all(&mut self) {
        self.assertions.clear();
        self.sort_env.clear();
        self.logic = None;
        self.sort_conflict = None;
    }

    /// Snapshot — clone for `PushScope`.
    pub fn snapshot(&self) -> Self {
        Engine {
            sort_env: self.sort_env.clone(),
            assertions: self.assertions.clone(),
            logic: self.logic,
            sort_conflict: self.sort_conflict.clone(),
        }
    }

    /// Check whether the current assertion set is satisfiable.
    ///
    /// ## Tactic selection
    ///
    /// The engine inspects the variable sorts and the logic declaration:
    ///
    /// | Sorts present | Logic | Tactic |
    /// |---|---|---|
    /// | Bool only | `QF_Bool` / not set | SAT (CDCL) |
    /// | Int only or mixed Bool+Int | `QF_LIA` / not set | LIA (Cooper) + SAT for Bool residual |
    /// | BitVec (with or without Bool) | `QF_BV` / not set | BV (bit-blasting + CDCL), UNSAT certified by `drat-check` |
    /// | BitVec mixed with Int | any | `Unknown` |
    /// | Real, Array, Uninterpreted | any | `Unknown` |
    /// | Quantified predicates | any | `Unknown` |
    pub fn check_sat(&self) -> SolverResult {
        self.check_sat_certified().0
    }

    /// Check whether the current assertion set is satisfiable, and when
    /// `QF_Bool` or `QF_BV` proves `Unsat`, return the `drat-check`-verified
    /// [`UnsatCertificate`].
    pub fn check_sat_certified(&self) -> (SolverResult, Option<UnsatCertificate>) {
        if let Some(conflict) = &self.sort_conflict {
            return (SolverResult::Unknown(conflict.clone()), None);
        }

        // Fast path: empty conjunction is trivially SAT.
        if self.assertions.is_empty() {
            let model = self.trivial_model();
            return (SolverResult::Sat(model), None);
        }

        // Reject unsupported logics up-front.
        if let Some(logic) = self.logic {
            if !is_supported_logic(logic) {
                return (
                    SolverResult::Unknown(format!(
                        "logic {logic} is not yet supported (supported: QF_Bool, QF_LIA, QF_BV)"
                    )),
                    None,
                );
            }
        }

        // Reject unsupported sorts.
        if let Some(bad) = self.unsupported_sort_in_env() {
            return (
                SolverResult::Unknown(format!(
                    "sort `{bad}` is not yet supported (supported: Bool, Int, BitVec up to {} bits)",
                    bv::MAX_BV_WIDTH
                )),
                None,
            );
        }

        // Reject quantifiers in the assertions.
        if self.assertions.iter().any(has_quantifier) {
            return (
                SolverResult::Unknown(
                    "quantified predicates are not supported in v1 (degrade to runtime check)".into(),
                ),
                None,
            );
        }

        // Classify the formula by sorts present (including ground Int/BV literals).
        let has_int = self.sort_env.values().any(|s| matches!(s, Sort::Int))
            || self.assertions.iter().any(mentions_int_syntax);
        let has_bool = self.sort_env.values().any(|s| matches!(s, Sort::Bool));
        // Bit-vector *syntax* counts too: `(= #b01 #b01)` mentions no
        // BitVec variable but must never reach the LIA tactic.
        let has_bv = self.sort_env.values().any(|s| matches!(s, Sort::BitVec(_)))
            || self.assertions.iter().any(mentions_bv_syntax);

        if has_bv && has_int {
            return (
                SolverResult::Unknown(
                    "BitVec mixed with Int is not supported (no combination of BV and LIA yet)".into(),
                ),
                None,
            );
        }
        if has_bv || self.logic == Some(Logic::QF_BV) {
            // Bit-vectors (and any Booleans alongside them) go to the BV
            // tactic, which also handles pure-Bool QF_BV problems.
            bv::BvTactic::solve_certified(&self.assertions, &self.sort_env)
        } else if has_int {
            // LIA reads anything it cannot evaluate as `false`, so anything
            // outside its fragment must be refused before it gets there.
            for p in &self.assertions {
                if let Some(why) = lia_fragment_violation(p, &self.sort_env) {
                    return (
                        SolverResult::Unknown(format!("outside the LIA fragment: {why}")),
                        None,
                    );
                }
            }
            // LIA path.  Booleans are handled via substitution in the LIA
            // tactic — we ground Bool variables to {0, 1} and let Cooper
            // reduce them.
            (self.solve_lia(has_bool), None)
        } else {
            // Pure boolean.
            self.solve_sat_certified()
        }
    }

    // --- internal helpers ---------------------------------------------------

    /// Build a trivial (all-zero/false) model from the sort env.
    fn trivial_model(&self) -> Model {
        let mut m = Model::new();
        for (name, sort) in &self.sort_env {
            let v = default_value_for_sort(sort);
            if let Some(v) = v {
                m.insert(name.clone(), v);
            }
        }
        m
    }

    /// Return the name of the first variable whose sort isn't supported
    /// (`Bool`, `Int`, and `BitVec` of width 1..=`MAX_BV_WIDTH`).
    fn unsupported_sort_in_env(&self) -> Option<String> {
        for (name, sort) in &self.sort_env {
            let ok = match sort {
                Sort::Bool | Sort::Int => true,
                Sort::BitVec(w) => (1..=bv::MAX_BV_WIDTH).contains(&(*w as usize)),
                _ => false,
            };
            if !ok {
                return Some(name.clone());
            }
        }
        None
    }

    /// Solve a formula that has at least one Int variable via the LIA tactic.
    ///
    /// Strategy:
    /// 1. Convert assertions to the LIA tactic's input format (linear
    ///    constraints over integer variables).
    /// 2. Let [`lia::LiaTactic`] search for a satisfying assignment.
    /// 3. If SAT and there are Bool-only predicates, verify them
    ///    consistently using the SAT tactic.
    fn solve_lia(&self, _has_bool: bool) -> SolverResult {
        // Sorted, so the search order (and so any Unknown) is reproducible
        // run to run rather than following HashMap iteration.
        let mut int_vars: Vec<String> = self.sort_env
            .iter()
            .filter(|(_, s)| matches!(s, Sort::Int))
            .map(|(n, _)| n.clone())
            .collect();
        int_vars.sort();
        let mut bool_vars: Vec<String> = self.sort_env
            .iter()
            .filter(|(_, s)| matches!(s, Sort::Bool))
            .map(|(n, _)| n.clone())
            .collect();
        bool_vars.sort();

        let result = lia::LiaTactic::solve(&self.assertions, &int_vars, &bool_vars);

        match result {
            SolverResult::Sat(ref model) => {
                // Verify that all assertions hold under the proposed model.
                // This is a completeness check — the Cooper-based solver may
                // produce an assignment that satisfies the LIA fragment but
                // not a Bool predicate that was wired in.
                let ok = self.assertions.iter().all(|p| eval_bool(p, model));
                if ok {
                    result
                } else {
                    // Try again with more constraints (simplistic; works for
                    // the small formulae we target in v1).
                    SolverResult::Unknown(
                        "model candidate failed verification — mixed LIA+Bool exhausted".into(),
                    )
                }
            }
            other => other,
        }
    }

    /// Solve a pure-Bool formula via the SAT tactic after sort-checking every
    /// assertion against `self.sort_env` (preventing undeclared variables or
    /// non-Bool assertions from reaching `SatTactic`).
    fn solve_sat_certified(&self) -> (SolverResult, Option<UnsatCertificate>) {
        for p in &self.assertions {
            if depth_of(p) > MAX_PREDICATE_DEPTH {
                return (
                    SolverResult::Unknown(format!(
                        "predicate depth exceeds MAX_PREDICATE_DEPTH ({MAX_PREDICATE_DEPTH})"
                    )),
                    None,
                );
            }
            match infer_sort(p, &self.sort_env) {
                Ok(Sort::Bool) => {}
                Ok(other) => {
                    return (
                        SolverResult::Unknown(format!(
                            "outside the QF_Bool fragment: assertion has sort {other}, not Bool"
                        )),
                        None,
                    );
                }
                Err(err) => {
                    return (
                        SolverResult::Unknown(format!("outside the QF_Bool fragment: {err}")),
                        None,
                    );
                }
            }
        }
        let mut bool_vars: Vec<String> = self
            .sort_env
            .iter()
            .filter(|(_, s)| matches!(s, Sort::Bool))
            .map(|(n, _)| n.clone())
            .collect();
        bool_vars.sort();
        sat::SatTactic::solve_certified(&self.assertions, &bool_vars)
    }
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new()
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The direct sub-predicates of `p`. A variant added to the
/// non-exhaustive `Predicate` later reports none.
fn children(p: &Predicate) -> Vec<&Predicate> {
    match p {
        Predicate::Bool(_) | Predicate::Var(_) | Predicate::Int(_) | Predicate::Real(_) => vec![],
        Predicate::Apply { args, .. } => args.iter().collect(),
        Predicate::And(ps) | Predicate::Or(ps) | Predicate::Add(ps) => ps.iter().collect(),
        Predicate::Not(a) | Predicate::Mul { term: a, .. } => vec![a],
        Predicate::Forall { body, .. } | Predicate::Exists { body, .. } => vec![body],
        Predicate::Implies(a, b)
        | Predicate::Iff(a, b)
        | Predicate::Eq(a, b)
        | Predicate::NEq(a, b)
        | Predicate::Sub(a, b)
        | Predicate::Le(a, b)
        | Predicate::Lt(a, b)
        | Predicate::Ge(a, b)
        | Predicate::Gt(a, b)
        | Predicate::Select { arr: a, idx: b } => vec![a, b],
        Predicate::Ite(a, b, c) | Predicate::Store { arr: a, idx: b, val: c } => vec![a, b, c],
        _ => vec![],
    }
}

/// Does `p` contain integer literals or arithmetic/comparison operators?
/// Walks with an explicit stack so deeply nested predicates cannot overflow.
fn mentions_int_syntax(p: &Predicate) -> bool {
    let mut stack = vec![p];
    while let Some(q) = stack.pop() {
        match q {
            // SMT-LIB indexed BV identifiers such as `(_ bv0 8)` or `(_ extract 3 0)`
            // carry integer index parameters, not LIA arithmetic terms.
            Predicate::Apply { f, args } if f == "_" => {
                stack.extend(args.iter().filter(|a| !matches!(a, Predicate::Int(_))));
            }
            Predicate::Int(_)
            | Predicate::Add(_)
            | Predicate::Sub(..)
            | Predicate::Mul { .. }
            | Predicate::Le(..)
            | Predicate::Lt(..)
            | Predicate::Ge(..)
            | Predicate::Gt(..) => return true,
            _ => stack.extend(children(q)),
        }
    }
    false
}

/// Does `p` contain bit-vector syntax: a `#b`/`#x` literal, an indexed
/// `(_ …)` term, or a `bv…` operator? Walks with an explicit stack, so it is
/// safe on predicates of any depth.
fn mentions_bv_syntax(p: &Predicate) -> bool {
    let mut stack = vec![p];
    while let Some(q) = stack.pop() {
        match q {
            Predicate::Var(name) if name.starts_with('#') => return true,
            Predicate::Apply { f, .. } if f == "_" || f.starts_with("bv") => return true,
            _ => stack.extend(children(q)),
        }
    }
    false
}

/// Why `p` is outside what the LIA tactic can evaluate, if it is.
///
/// The LIA tactic's evaluator turns anything it cannot evaluate into
/// `false`, and `false` under a `not` into `true`. An unsupported construct
/// therefore does not fail loudly; it gives a wrong `Unsat` or a wrong
/// `Sat`. So, before LIA runs, every assertion must:
///
/// - sort-check as `Bool` under the declared sorts (no undeclared names, no
///   `Int` compared with `Bool`);
/// - use only the constructs the evaluator handles: Booleans, integers,
///   declared variables, the connectives, `+ - *`, comparisons and `ite`.
fn lia_fragment_violation(p: &Predicate, env: &SortEnv) -> Option<String> {
    if depth_of(p) > MAX_PREDICATE_DEPTH {
        return Some(format!("deeper than MAX_PREDICATE_DEPTH ({MAX_PREDICATE_DEPTH})"));
    }
    // Integer literals and coefficients stay far from the i128 edge, so the
    // LIA search's bound arithmetic (`lo + width`, `hi − lo`, `k ± 1`) cannot
    // overflow.
    const MAX_LIA_LITERAL: i128 = 1 << 62;
    let mut stack = vec![p];
    while let Some(q) = stack.pop() {
        match q {
            Predicate::Int(n) | Predicate::Mul { coef: n, .. } if n.unsigned_abs() > MAX_LIA_LITERAL as u128 => {
                return Some(format!("integer {n} beyond ±2^62"));
            }
            // Arithmetic and comparisons take integers: `infer_sort` lets
            // `(+ p q)` over Booleans through, and the search would read it
            // as 0/1 arithmetic.
            Predicate::Add(_)
            | Predicate::Sub(..)
            | Predicate::Mul { .. }
            | Predicate::Le(..)
            | Predicate::Lt(..)
            | Predicate::Ge(..)
            | Predicate::Gt(..) => {
                for c in children(q) {
                    match infer_sort(c, env) {
                        Ok(Sort::Int) => {}
                        Ok(other) => return Some(format!("arithmetic on a {other} operand")),
                        Err(e) => return Some(e.to_string()),
                    }
                }
            }
            _ => {}
        }
        let ok = matches!(
            q,
            Predicate::Bool(_)
                | Predicate::Int(_)
                | Predicate::Var(_)
                | Predicate::And(_)
                | Predicate::Or(_)
                | Predicate::Not(_)
                | Predicate::Implies(..)
                | Predicate::Iff(..)
                | Predicate::Eq(..)
                | Predicate::NEq(..)
                | Predicate::Add(_)
                | Predicate::Sub(..)
                | Predicate::Mul { .. }
                | Predicate::Le(..)
                | Predicate::Lt(..)
                | Predicate::Ge(..)
                | Predicate::Gt(..)
                | Predicate::Ite(..)
        );
        if !ok {
            return Some(format!("unsupported term {q:?}"));
        }
        stack.extend(children(q));
    }
    match infer_sort(p, env) {
        Ok(Sort::Bool) => None,
        Ok(other) => Some(format!("assertion has sort {other}, not Bool")),
        Err(e) => Some(e.to_string()),
    }
}

fn is_supported_logic(logic: Logic) -> bool {
    matches!(logic, Logic::QF_Bool | Logic::QF_LIA | Logic::QF_BV)
}

fn default_value_for_sort(sort: &Sort) -> Option<Value> {
    match sort {
        Sort::Bool => Some(Value::Bool(false)),
        Sort::Int => Some(Value::Int(0)),
        Sort::Real => Some(Value::Real(0, 1)),
        // Capped: a declared-but-unused `(_ BitVec 4000000000)` must not
        // allocate four billion bits for a trivial model.
        Sort::BitVec(w) if (1..=bv::MAX_BV_WIDTH).contains(&(*w as usize)) => {
            Some(Value::BitVec(vec![false; *w as usize]))
        }
        _ => None,
    }
}

/// Return `true` if `p` contains a quantifier anywhere.
/// Walks with an explicit heap stack so over-deep trees never overflow the thread stack.
fn has_quantifier(p: &Predicate) -> bool {
    let mut stack = vec![p];
    while let Some(q) = stack.pop() {
        match q {
            Predicate::Forall { .. } | Predicate::Exists { .. } => return true,
            _ => stack.extend(children(q)),
        }
    }
    false
}

/// Evaluate a predicate to a boolean under a model.
/// Returns `false` if the predicate is undecidable (e.g. unknown variable).
pub(crate) fn eval_bool(p: &Predicate, model: &Model) -> bool {
    match eval_int_or_bool(p, model) {
        EvalResult::Bool(b) => b,
        EvalResult::Int(n) => n != 0,
        EvalResult::Unknown => false,
    }
}

/// Internal evaluation result.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EvalResult {
    Bool(bool),
    Int(i128),
    Unknown,
}

/// Recursively evaluate `p` under `model`.
pub(crate) fn eval_int_or_bool(p: &Predicate, model: &Model) -> EvalResult {
    match p {
        Predicate::Bool(b) => EvalResult::Bool(*b),
        Predicate::Int(n) => EvalResult::Int(*n),
        Predicate::Real(_) => EvalResult::Unknown,
        Predicate::Var(name) => match model.get(name) {
            Some(Value::Bool(b)) => EvalResult::Bool(*b),
            Some(Value::Int(n)) => EvalResult::Int(*n),
            _ => EvalResult::Unknown,
        },
        // The connectives are three-valued (Kleene logic): an operand that
        // cannot be evaluated makes the result unknown unless another operand
        // already decides it. Unknown must never quietly become `false`:
        // under a `not` it would become `true`, and either way the LIA search
        // could report a wrong UNSAT or SAT.
        Predicate::And(parts) => {
            let mut unknown = false;
            for part in parts {
                match truth(part, model) {
                    Some(false) => return EvalResult::Bool(false),
                    Some(true) => {}
                    None => unknown = true,
                }
            }
            if unknown { EvalResult::Unknown } else { EvalResult::Bool(true) }
        }
        Predicate::Or(parts) => {
            let mut unknown = false;
            for part in parts {
                match truth(part, model) {
                    Some(true) => return EvalResult::Bool(true),
                    Some(false) => {}
                    None => unknown = true,
                }
            }
            if unknown { EvalResult::Unknown } else { EvalResult::Bool(false) }
        }
        Predicate::Not(inner) => match truth(inner, model) {
            Some(b) => EvalResult::Bool(!b),
            None => EvalResult::Unknown,
        },
        Predicate::Implies(a, b) => match (truth(a, model), truth(b, model)) {
            (Some(false), _) | (_, Some(true)) => EvalResult::Bool(true),
            (Some(true), Some(false)) => EvalResult::Bool(false),
            _ => EvalResult::Unknown,
        },
        Predicate::Iff(a, b) => match (truth(a, model), truth(b, model)) {
            (Some(x), Some(y)) => EvalResult::Bool(x == y),
            _ => EvalResult::Unknown,
        },
        Predicate::Eq(a, b) | Predicate::NEq(a, b) => {
            let same = match (eval_int_or_bool(a, model), eval_int_or_bool(b, model)) {
                (EvalResult::Int(x), EvalResult::Int(y)) => Some(x == y),
                (EvalResult::Bool(x), EvalResult::Bool(y)) => Some(x == y),
                // The LIA search grounds Bool variables as the integers 0
                // and 1, so a Bool variable meets a Boolean as an integer.
                // Callers only evaluate well-sorted predicates (the engine
                // sort-checks before LIA), so this pairing always means a
                // grounded Bool, compared by truth value.
                (EvalResult::Int(x), EvalResult::Bool(y)) | (EvalResult::Bool(y), EvalResult::Int(x)) => {
                    Some((x != 0) == y)
                }
                _ => None,
            };
            match same {
                Some(s) => EvalResult::Bool(if matches!(p, Predicate::Eq(..)) { s } else { !s }),
                None => EvalResult::Unknown,
            }
        }
        // Arithmetic is exact: an overflow is unknown, never a clamped value
        // (saturation once made `n + MAX > n + MAX − 1` false).
        Predicate::Add(parts) => {
            let mut sum = 0i128;
            for part in parts {
                match eval_int_or_bool(part, model) {
                    EvalResult::Int(n) => match sum.checked_add(n) {
                        Some(s) => sum = s,
                        None => return EvalResult::Unknown,
                    },
                    _ => return EvalResult::Unknown,
                }
            }
            EvalResult::Int(sum)
        }
        Predicate::Sub(a, b) => {
            match (eval_int_or_bool(a, model), eval_int_or_bool(b, model)) {
                (EvalResult::Int(x), EvalResult::Int(y)) => {
                    x.checked_sub(y).map_or(EvalResult::Unknown, EvalResult::Int)
                }
                _ => EvalResult::Unknown,
            }
        }
        Predicate::Mul { coef, term } => {
            match eval_int_or_bool(term, model) {
                EvalResult::Int(n) => coef.checked_mul(n).map_or(EvalResult::Unknown, EvalResult::Int),
                _ => EvalResult::Unknown,
            }
        }
        Predicate::Le(a, b) => cmp_eval(a, b, model, |x, y| x <= y),
        Predicate::Lt(a, b) => cmp_eval(a, b, model, |x, y| x < y),
        Predicate::Ge(a, b) => cmp_eval(a, b, model, |x, y| x >= y),
        Predicate::Gt(a, b) => cmp_eval(a, b, model, |x, y| x > y),
        Predicate::Ite(c, t, e) => match truth(c, model) {
            Some(true) => eval_int_or_bool(t, model),
            Some(false) => eval_int_or_bool(e, model),
            None => EvalResult::Unknown,
        },
        // Unsupported in evaluation: Apply, quantifiers, arrays.
        _ => EvalResult::Unknown,
    }
}

/// The truth value of `p`, or `None` if it cannot be evaluated. An integer
/// in Boolean position is a grounded Bool variable: true iff non-zero.
pub(crate) fn truth(p: &Predicate, model: &Model) -> Option<bool> {
    match eval_int_or_bool(p, model) {
        EvalResult::Bool(b) => Some(b),
        EvalResult::Int(n) => Some(n != 0),
        EvalResult::Unknown => None,
    }
}

fn cmp_eval(
    a: &Predicate,
    b: &Predicate,
    model: &Model,
    op: impl Fn(i128, i128) -> bool,
) -> EvalResult {
    match (eval_int_or_bool(a, model), eval_int_or_bool(b, model)) {
        (EvalResult::Int(x), EvalResult::Int(y)) => EvalResult::Bool(op(x, y)),
        _ => EvalResult::Unknown,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_engine(vars: &[(&str, Sort)]) -> Engine {
        let mut e = Engine::new();
        for (name, sort) in vars {
            e.declare_var(*name, sort.clone());
        }
        e
    }

    // ---------- SolverResult helpers ----------

    #[test]
    fn solver_result_predicates() {
        let sat = SolverResult::Sat(Model::new());
        assert!(sat.is_sat());
        assert!(!sat.is_unsat());
        assert!(!sat.is_unknown());
        assert!(sat.model().is_some());

        let unsat = SolverResult::Unsat;
        assert!(unsat.is_unsat());
        assert!(!unsat.is_sat());
        assert!(unsat.model().is_none());

        let unk = SolverResult::Unknown("x".into());
        assert!(unk.is_unknown());
        assert!(unk.model().is_none());
    }

    // ---------- Model ----------

    #[test]
    fn model_insert_and_get() {
        let mut m = Model::new();
        m.insert("x", Value::Int(42));
        m.insert("b", Value::Bool(true));
        assert_eq!(m.get("x"), Some(&Value::Int(42)));
        assert_eq!(m.get("b"), Some(&Value::Bool(true)));
        assert_eq!(m.get("z"), None);
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn value_display() {
        assert_eq!(Value::Bool(true).to_string(), "true");
        assert_eq!(Value::Int(-7).to_string(), "-7");
        assert_eq!(Value::Real(3, 4).to_string(), "3/4");
        assert_eq!(Value::Real(5, 1).to_string(), "5");
    }

    // ---------- Empty conjunction ----------

    #[test]
    fn empty_assertions_is_sat() {
        let e = make_engine(&[("x", Sort::Int)]);
        let r = e.check_sat();
        assert!(r.is_sat());
    }

    // ---------- Unsupported logic/sort → Unknown ----------

    #[test]
    fn unsupported_logic_returns_unknown() {
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.set_logic(Logic::QF_LRA);
        e.assert(Predicate::Ge(Box::new(Predicate::Var("x".into())), Box::new(Predicate::Int(0))));
        assert!(e.check_sat().is_unknown());
    }

    #[test]
    fn unsupported_sort_returns_unknown() {
        let mut e = make_engine(&[("x", Sort::Real)]);
        e.assert(Predicate::Ge(Box::new(Predicate::Var("x".into())), Box::new(Predicate::Int(0))));
        assert!(e.check_sat().is_unknown());
    }

    #[test]
    fn quantifier_returns_unknown() {
        let mut e = make_engine(&[]);
        e.assert(Predicate::Forall {
            var: "x".into(),
            sort: Sort::Int,
            body: Box::new(Predicate::Ge(
                Box::new(Predicate::Var("x".into())),
                Box::new(Predicate::Int(0)),
            )),
        });
        assert!(e.check_sat().is_unknown());
    }

    // ---------- Pure bool ----------

    #[test]
    fn trivial_bool_true_is_sat() {
        let mut e = make_engine(&[("b", Sort::Bool)]);
        e.assert(Predicate::Bool(true));
        assert!(e.check_sat().is_sat());
    }

    #[test]
    fn trivial_bool_false_is_unsat() {
        let mut e = make_engine(&[("b", Sort::Bool)]);
        e.assert(Predicate::Bool(false));
        assert!(e.check_sat().is_unsat());
    }

    // ---------- LIA: simple range ----------

    #[test]
    fn lia_range_sat() {
        // x ≥ 0 ∧ x ≤ 100  →  SAT (x = 0 is a witness)
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::Ge(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(0)),
        ));
        e.assert(Predicate::Le(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(100)),
        ));
        let r = e.check_sat();
        assert!(r.is_sat());
        let m = r.model().unwrap();
        let x = m.get("x").unwrap().as_int().unwrap();
        assert!((0..=100).contains(&x), "model x={x} not in [0,100]");
    }

    #[test]
    fn lia_contradiction_is_unsat() {
        // x ≥ 10 ∧ x ≤ 5  →  UNSAT
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::Ge(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(10)),
        ));
        e.assert(Predicate::Le(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(5)),
        ));
        assert!(e.check_sat().is_unsat());
    }

    #[test]
    fn lia_equality_sat() {
        // x = 42  →  SAT (x = 42)
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::Eq(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(42)),
        ));
        let r = e.check_sat();
        assert!(r.is_sat());
        let x = r.model().unwrap().get("x").unwrap().as_int().unwrap();
        assert_eq!(x, 42);
    }

    #[test]
    fn lia_disequality_sat() {
        // x ≠ 0  →  SAT (x = 1 is a witness)
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::NEq(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(0)),
        ));
        assert!(e.check_sat().is_sat());
    }

    #[test]
    fn lia_two_variable_sum() {
        // x ≥ 0 ∧ y ≥ 0 ∧ x + y ≤ 100  →  SAT
        let mut e = make_engine(&[("x", Sort::Int), ("y", Sort::Int)]);
        e.assert(Predicate::Ge(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(0)),
        ));
        e.assert(Predicate::Ge(
            Box::new(Predicate::Var("y".into())),
            Box::new(Predicate::Int(0)),
        ));
        e.assert(Predicate::Le(
            Box::new(Predicate::Add(vec![
                Predicate::Var("x".into()),
                Predicate::Var("y".into()),
            ])),
            Box::new(Predicate::Int(100)),
        ));
        let r = e.check_sat();
        assert!(r.is_sat(), "expected SAT, got {r:?}");
        let m = r.model().unwrap();
        let x = m.get("x").unwrap().as_int().unwrap();
        let y = m.get("y").unwrap().as_int().unwrap();
        assert!(x >= 0 && y >= 0 && x + y <= 100, "model violated: x={x} y={y}");
    }

    #[test]
    fn lia_strict_lt_sat() {
        // x > 5  →  SAT (x = 6 is a witness)
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::Gt(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(5)),
        ));
        let r = e.check_sat();
        assert!(r.is_sat());
        let x = r.model().unwrap().get("x").unwrap().as_int().unwrap();
        assert!(x > 5, "expected x > 5, got x={x}");
    }

    #[test]
    fn lia_strict_contradiction() {
        // x > 5 ∧ x < 6 → UNSAT over integers (no integer between 5 and 6)
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::Gt(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(5)),
        ));
        e.assert(Predicate::Lt(
            Box::new(Predicate::Var("x".into())),
            Box::new(Predicate::Int(6)),
        ));
        assert!(e.check_sat().is_unsat());
    }

    // ---------- Snapshot / reset ----------

    #[test]
    fn snapshot_restore() {
        let mut e = make_engine(&[("x", Sort::Int)]);
        e.assert(Predicate::Ge(Box::new(Predicate::Var("x".into())), Box::new(Predicate::Int(0))));
        let snap = e.snapshot();
        e.assert(Predicate::Le(Box::new(Predicate::Var("x".into())), Box::new(Predicate::Int(-1))));
        // After adding a contradiction the engine is UNSAT.
        assert!(e.check_sat().is_unsat());
        // Restoring the snapshot brings back SAT.
        let e2 = snap;
        assert!(e2.check_sat().is_sat());
    }

    // ---------- eval helpers ----------

    #[test]
    fn eval_bool_literals() {
        let m = Model::new();
        assert!(eval_bool(&Predicate::Bool(true), &m));
        // Three-valued connectives: unknown is never quietly false.
        let unk = Predicate::Var("undeclared".into());
        let not_unk = Predicate::Not(Box::new(unk.clone()));
        assert_eq!(eval_int_or_bool(&not_unk, &m), EvalResult::Unknown);
        let t = Predicate::Bool(true);
        let f = Predicate::Bool(false);
        assert_eq!(eval_int_or_bool(&Predicate::And(vec![unk.clone(), t.clone()]), &m), EvalResult::Unknown);
        assert_eq!(eval_int_or_bool(&Predicate::And(vec![unk.clone(), f.clone()]), &m), EvalResult::Bool(false));
        assert_eq!(eval_int_or_bool(&Predicate::Or(vec![unk.clone(), f.clone()]), &m), EvalResult::Unknown);
        assert_eq!(eval_int_or_bool(&Predicate::Or(vec![unk.clone(), t.clone()]), &m), EvalResult::Bool(true));
        let imp = |a: &Predicate, b: &Predicate| Predicate::Implies(Box::new(a.clone()), Box::new(b.clone()));
        assert_eq!(eval_int_or_bool(&imp(&f, &unk), &m), EvalResult::Bool(true));
        assert_eq!(eval_int_or_bool(&imp(&unk, &t), &m), EvalResult::Bool(true));
        assert_eq!(eval_int_or_bool(&imp(&t, &f), &m), EvalResult::Bool(false));
        assert_eq!(eval_int_or_bool(&imp(&t, &unk), &m), EvalResult::Unknown);
        assert_eq!(
            eval_int_or_bool(&Predicate::Iff(Box::new(unk.clone()), Box::new(t.clone())), &m),
            EvalResult::Unknown
        );
        assert_eq!(
            eval_int_or_bool(&Predicate::Ite(Box::new(unk.clone()), Box::new(t.clone()), Box::new(f.clone())), &m),
            EvalResult::Unknown
        );
        // Exact arithmetic: overflow is unknown, not a clamped value.
        let max = Predicate::Int(i128::MAX);
        let one = Predicate::Int(1);
        assert_eq!(eval_int_or_bool(&Predicate::Add(vec![max.clone(), one.clone()]), &m), EvalResult::Unknown);
        assert_eq!(
            eval_int_or_bool(&Predicate::Sub(Box::new(Predicate::Int(i128::MIN)), Box::new(one.clone())), &m),
            EvalResult::Unknown
        );
        assert_eq!(eval_int_or_bool(&Predicate::Mul { coef: 2, term: Box::new(max) }, &m), EvalResult::Unknown);
        // A grounded Bool (an integer) meets a Boolean by truth value.
        let eq = Predicate::Eq(Box::new(Predicate::Int(1)), Box::new(t.clone()));
        assert_eq!(eval_int_or_bool(&eq, &m), EvalResult::Bool(true));
        let neq = Predicate::NEq(Box::new(f), Box::new(Predicate::Int(0)));
        assert_eq!(eval_int_or_bool(&neq, &m), EvalResult::Bool(false));
        assert_eq!(truth(&Predicate::Int(2), &m), Some(true));
        assert!(!eval_bool(&Predicate::Bool(false), &m));
    }

    #[test]
    fn eval_add_and_compare() {
        let mut m = Model::new();
        m.insert("x", Value::Int(10));
        m.insert("y", Value::Int(5));
        // x + y = 15 ≥ 10
        let p = Predicate::Ge(
            Box::new(Predicate::Add(vec![
                Predicate::Var("x".into()),
                Predicate::Var("y".into()),
            ])),
            Box::new(Predicate::Int(10)),
        );
        assert!(eval_bool(&p, &m));
    }

    #[test]
    fn ground_int_assertions_validate_all_sibling_assertions_and_iterative_quantifier_walk() {
        // 1. `(<= 1 2)` followed by ill-sorted `(= 2 false)` or undeclared var must return Unknown, never Unsat/Sat.
        let mut e1 = Engine::new();
        e1.assert(Predicate::Le(Box::new(Predicate::Int(1)), Box::new(Predicate::Int(2))));
        e1.assert(Predicate::Eq(Box::new(Predicate::Int(2)), Box::new(Predicate::Bool(false))));
        assert!(matches!(e1.check_sat(), SolverResult::Unknown(_)));

        let mut e2 = Engine::new();
        e2.assert(Predicate::Le(Box::new(Predicate::Int(2)), Box::new(Predicate::Int(1))));
        e2.assert(Predicate::Var("undeclared_x".into()));
        assert!(matches!(e2.check_sat(), SolverResult::Unknown(_)));

        // 2. Mixed ground BV + ground Int must be rejected as mixed BV+LIA.
        let mut e3 = Engine::new();
        e3.assert(Predicate::Eq(
            Box::new(Predicate::Var("#b01".into())),
            Box::new(Predicate::Var("#b01".into())),
        ));
        e3.assert(Predicate::Le(Box::new(Predicate::Int(1)), Box::new(Predicate::Int(2))));
        assert!(matches!(e3.check_sat(), SolverResult::Unknown(_)));

        // 3. Over-deep programmatic tree (> MAX_PREDICATE_DEPTH) must not overflow stack in `has_quantifier`.
        let mut deep = Predicate::Bool(true);
        for _ in 0..2000 {
            deep = Predicate::Not(Box::new(deep));
        }
        let mut e4 = Engine::new();
        e4.assert(Predicate::Le(Box::new(Predicate::Int(1)), Box::new(Predicate::Int(2))));
        e4.assert(deep);
        assert!(matches!(e4.check_sat(), SolverResult::Unknown(_)));
    }
}
