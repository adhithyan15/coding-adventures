//! # logic-core — the semantic core of a logic VM.
//!
//! This crate is the data layer of a logic programming engine: terms,
//! variables, substitutions, and first-order unification.
//!
//! It is a Rust port of the Python `logic-core` package, which in turn
//! implements the language-agnostic specification in
//! [`code/specs/LP00-logic-core.md`](../../../specs/LP00-logic-core.md). The
//! Python version remains the canonical reference; this crate mirrors its
//! shape as closely as Rust's type system permits.
//!
//! ## The Term Universe
//!
//! Logic programming reasons over *terms*. A term is one of:
//!
//! - an **atom**, a zero-arity symbolic constant such as `homer` or `[]`;
//! - a **number**, integer or floating-point;
//! - a **string**, distinct from an atom because quoted Prolog literals
//!   carry case and whitespace;
//! - a **logic variable**, a placeholder that can be bound during search;
//! - a **compound** term, a functor applied to a list of argument terms,
//!   e.g. `father(homer, bart)`.
//!
//! Lists are represented in two equivalent ways: an ergonomic
//! [`logic_list`] constructor for human use, and the canonical Prolog
//! `'.'/2` / `[]` cons-cell encoding internally.
//!
//! ## Substitutions and Unification
//!
//! A [`Substitution`] is a partial map from variable id to term — the
//! result of binding variables during a query. **Unification** asks: given
//! two terms, is there a substitution that makes them syntactically equal?
//! [`unify`] is its implementation, with the **occurs-check** enabled
//! (i.e., `X = f(X)` fails rather than producing a cyclic term).
//!
//! Substitutions are persistent in spirit (cloning is cheap because the
//! underlying map is small for typical Prolog programs). Extensions are
//! returned as new values rather than mutating in place, which keeps
//! backtracking — to be added in a later crate — a matter of dropping
//! references rather than undoing writes.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

mod unify_evidence;

pub use unify_evidence::{
    compound_bytes, ground_bytes, list_bytes, occurs_bytes, var_bind_bytes, var_var_bytes,
};

// ---------------------------------------------------------------------------
// Numbers — int and float kept distinct so equality is exact for integers
// ---------------------------------------------------------------------------

/// A numeric logic term.
///
/// Three variants, kept **distinct** so that a value keeps exactly the shape it
/// was written or computed in:
///
/// | variant        | holds                        | when it appears                                   |
/// |----------------|------------------------------|---------------------------------------------------|
/// | `Int(i64)`     | a small machine integer      | integer literals that fit `i64`; integer results  |
/// | `Exact(..)`    | an unbounded exact decimal   | any decimal literal — `3.14159…`, `6.022e23` — so no digit is lost at parse time |
/// | `Float(f64)`   | a labeled **lossy** `f64`    | the inherently-approximate / explicitly-exported value (a float backend, an approximate mode) |
///
/// Why three and not two: before `Exact`, a decimal literal was parsed straight
/// to `f64`, so `pi` written to 39 digits came back at ~16 — truncated at parse
/// time, upstream of every big number (see `code/specs/ADJ-EXACT-NUMBERS.md`).
/// `Exact` gives a written decimal somewhere lossless to live; `f64` is now only
/// the *labeled lossy export*, never the silent default.
///
/// **Display of `Exact` is a superset of the old `f64` output.** An `Exact` with
/// ≤ 17 significant digits (everything an `f64` can represent) renders through its
/// `f64` canonical form, so its printed string is byte-for-byte what the value
/// showed before literals were stored exactly (scientific notation for extreme
/// magnitudes, trailing-zero normalization, and so on). Only a value that exceeds
/// the `f64` budget — π to 39 places — prints its full exact digit string. Nothing
/// that already fit an `f64` changes how it looks.
///
/// **Equality / unification stays variant-distinct**, following Prolog tradition:
/// `1 = 1.0` does **not** unify because they are distinct ground terms, and
/// `Exact` joins as a third distinct term (`Int(1)`, `Float(1.0)`, `Exact(1.0)`
/// are three different terms). *Numeric* reconciliation (`2.50` == `2.5`) is a
/// compute-layer concern (`ExactRational`), not ground-term unification.
///
/// Note `Number` is **no longer `Copy`**: `Exact` wraps a heap-backed
/// [`BigDecimal`], so the enum moves or clones like `Term` itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Number {
    Int(i64),
    Float(f64),
    Exact(bignum_core::BigDecimal),
}

impl Number {
    /// The **labeled lossy** `f64` export — the *only* sanctioned way to obtain
    /// an `f64` from a `Number`. `Int` widens exactly (all `i64` in range are
    /// representable up to 2^53 without loss and saturate predictably beyond),
    /// `Float` is already an `f64`, and `Exact` rounds to the nearest `f64` via
    /// [`BigDecimal::to_f64`]. The name is deliberately greppable so every place
    /// that drops to `f64` is auditable.
    pub fn to_f64_lossy(&self) -> f64 {
        match self {
            Number::Int(i) => *i as f64,
            Number::Float(x) => *x,
            Number::Exact(d) => d.to_f64(),
        }
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Number::Int(i) => write!(f, "{}", i),
            Number::Float(x) => write!(f, "{}", x),
            // The rendering policy that keeps exactness a *superset* of the old f64 behavior
            // (ADJ-EXACT-NUMBERS NX-2). An `f64` carries ~15–17 significant decimal digits, so:
            //
            //   * If the exact value has **≤ 17 significant digits**, it still round-trips
            //     through `f64` losslessly, and we render its `f64` canonical form. This is
            //     byte-for-byte what the value displayed *before* NX-2 lowered literals to
            //     `Exact` — including scientific notation for tiny/huge magnitudes
            //     (`6.62607015e-34`) and trailing-zero normalization (`20.180` → `20.18`) —
            //     so none of the existing rendered-string tests regress.
            //   * Otherwise (e.g. π to 39 places), the value cannot fit an `f64`, so we print
            //     every exact digit the `BigDecimal` carries. This is the whole point of the
            //     exact-numbers arc: the extra precision becomes visible in the binding, not
            //     silently truncated at 17 digits.
            Number::Exact(d) => {
                if d.significant_digits() <= 17 {
                    write!(f, "{}", d.to_f64())
                } else {
                    write!(f, "{}", d)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Logic variables — identity is the numeric id, the display name is cosmetic
// ---------------------------------------------------------------------------

static NEXT_VAR_ID: AtomicU64 = AtomicU64::new(0);

/// A bindable variable whose identity is its numeric id.
///
/// Two variables with the same display name are still different variables
/// unless they share the same id. This is deliberate: it means that
/// renaming a variable for readability never affects program semantics, and
/// that fresh variables introduced during clause renaming (the "freshening"
/// step in SLD resolution, in a later crate) never collide with existing
/// ones.
#[derive(Debug, Clone)]
pub struct LogicVar {
    pub id: u64,
    pub display_name: Option<String>,
}

impl LogicVar {
    /// Allocate a brand-new variable with a fresh id.
    ///
    /// The id counter is process-wide. Tests that depend on specific id
    /// values are fragile by construction; they should compare bindings
    /// through [`Substitution::walk`] or [`Substitution::walk_var`]
    /// instead of inspecting ids directly.
    pub fn fresh(display_name: Option<&str>) -> Self {
        Self {
            id: NEXT_VAR_ID.fetch_add(1, Ordering::Relaxed),
            display_name: display_name.map(|s| s.to_string()),
        }
    }
}

impl PartialEq for LogicVar {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for LogicVar {}

impl std::hash::Hash for LogicVar {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl fmt::Display for LogicVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.display_name {
            Some(name) => write!(f, "{}", name),
            None => write!(f, "_G{}", self.id),
        }
    }
}

// ---------------------------------------------------------------------------
// The term universe
// ---------------------------------------------------------------------------

/// A logic term — the universe everything in this crate operates on.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Atom(String),
    Num(Number),
    Str(String),
    Var(LogicVar),
    Compound { functor: String, args: Vec<Term> },
}

impl Term {
    /// What copying this node alone costs, in units of about one small node:
    /// names, text and digits count by their length, so a budget cannot be
    /// passed by one huge atom, variable name or number.
    pub fn node_weight(&self) -> usize {
        let text = match self {
            Term::Atom(s) | Term::Str(s) => s.len(),
            Term::Compound { functor, .. } => functor.len(),
            Term::Var(v) => v.display_name.as_ref().map_or(0, String::len),
            Term::Num(Number::Exact(d)) => d.mantissa().num_limbs() * 4,
            Term::Num(_) => 0,
        };
        1 + text / 64
    }
}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Term::Atom(s) => write!(f, "{}", s),
            Term::Num(n) => write!(f, "{}", n),
            Term::Str(s) => write!(f, "{:?}", s),
            Term::Var(v) => write!(f, "{}", v),
            Term::Compound { functor, args } => {
                write!(f, "{}(", functor)?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", a)?;
                }
                write!(f, ")")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Constructors — small, ergonomic builders for use in tests and downstream crates
// ---------------------------------------------------------------------------

/// Build an atom from any string-like value.
pub fn atom(name: impl Into<String>) -> Term {
    Term::Atom(name.into())
}

/// Build an integer numeric term.
pub fn int(value: i64) -> Term {
    Term::Num(Number::Int(value))
}

/// Build a floating-point numeric term.
pub fn float(value: f64) -> Term {
    Term::Num(Number::Float(value))
}

/// Build a string term (distinct from atom).
pub fn string(value: impl Into<String>) -> Term {
    Term::Str(value.into())
}

/// Allocate a fresh logic variable and return it wrapped in a `Term`.
///
/// The `display_name` is for human-readable output only and does not
/// influence variable identity. See [`LogicVar::fresh`].
pub fn var(display_name: &str) -> LogicVar {
    LogicVar::fresh(Some(display_name))
}

/// Build a compound term `functor(args...)`.
pub fn compound(functor: impl Into<String>, args: Vec<Term>) -> Term {
    Term::Compound {
        functor: functor.into(),
        args,
    }
}

/// Build a list term using the canonical Prolog `'.'/2` cons-cell encoding.
///
/// `logic_list(vec![a, b, c])` becomes `.(a, .(b, .(c, [])))`, which is how
/// real Prolog represents lists internally. The pretty-printer for `Term`
/// shows the full cons form for now; later crates may add the standard
/// `[a, b, c]` syntactic sugar at the surface level.
pub fn logic_list(items: Vec<Term>) -> Term {
    let mut result = atom("[]");
    for item in items.into_iter().rev() {
        result = compound(".", vec![item, result]);
    }
    result
}

// ---------------------------------------------------------------------------
// Substitutions and unification
// ---------------------------------------------------------------------------

/// A substitution — a partial map from variable id to bound term.
///
/// Cloning a substitution copies the underlying map. For typical Prolog
/// programs this map has tens to hundreds of entries, so cloning is cheap.
/// Sharing-aware persistent representations are an optimization for a later
/// crate; the API is already shaped to allow them without breaking callers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Substitution {
    bindings: HashMap<u64, Term>,
}

impl Substitution {
    /// The empty substitution.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Extend this substitution with a new binding, returning a new value.
    ///
    /// The original substitution is left unchanged. This is the operation
    /// every unification step uses internally; backtracking — in a later
    /// crate — simply drops the new substitution to recover the old one.
    pub fn extend(&self, var_id: u64, term: Term) -> Self {
        let mut new = self.bindings.clone();
        new.insert(var_id, term);
        Self { bindings: new }
    }

    /// Chase variable bindings until reaching a non-variable term or a
    /// variable that is not yet bound.
    ///
    /// This is the operation that turns a substitution into a *view* on
    /// the current state of a logic variable. It does **not** rewrite the
    /// substitution itself.
    pub fn walk(&self, term: &Term) -> Term {
        let mut current = term.clone();
        while let Term::Var(v) = &current {
            match self.bindings.get(&v.id) {
                Some(bound) => current = bound.clone(),
                None => break,
            }
        }
        current
    }

    /// [`walk`](Self::walk) without the clone, for callers that only look.
    pub fn resolve_ref<'a>(&'a self, term: &'a Term) -> &'a Term {
        let mut current = term;
        while let Term::Var(v) = current {
            match self.bindings.get(&v.id) {
                Some(bound) => current = bound,
                None => break,
            }
        }
        current
    }

    /// [`resolve_ref`](Self::resolve_ref) that pays one unit of `work` per
    /// binding followed. Variables can be bound in long chains, and following
    /// one again for each use costs far more than the terms involved suggest.
    pub fn resolve_within<'a>(
        &'a self,
        term: &'a Term,
        work: &mut u64,
    ) -> Result<&'a Term, UnifyBudgetExceeded> {
        let mut current = term;
        while let Term::Var(v) = current {
            match self.bindings.get(&v.id) {
                Some(bound) => {
                    *work = work.checked_sub(1).ok_or(UnifyBudgetExceeded)?;
                    current = bound;
                }
                None => break,
            }
        }
        Ok(current)
    }

    /// How many term nodes the bindings hold, which is what copying this
    /// substitution costs. Counting stops once it passes `limit`.
    pub fn term_nodes(&self, limit: usize) -> usize {
        let mut nodes = 0usize;
        let mut stack: Vec<&Term> = Vec::new();
        for bound in self.bindings.values() {
            stack.push(bound);
            while let Some(term) = stack.pop() {
                nodes += term.node_weight();
                if let Term::Compound { args, .. } = term {
                    stack.extend(args);
                }
            }
            if nodes > limit {
                break;
            }
        }
        nodes
    }

    /// Convenience: walk a variable by reference.
    pub fn walk_var(&self, v: &LogicVar) -> Term {
        self.walk(&Term::Var(v.clone()))
    }

    /// Return `true` if `var_id` occurs anywhere inside `term`, after
    /// walking through bindings. Used by [`unify`] to implement the
    /// occurs-check.
    fn occurs(&self, var_id: u64, term: &Term) -> bool {
        // By reference: `walk` would copy the whole subterm at every level.
        match self.resolve_ref(term) {
            Term::Var(v) => v.id == var_id,
            Term::Compound { args, .. } => args.iter().any(|a| self.occurs(var_id, a)),
            _ => false,
        }
    }
}

/// A metered unification used up its allowance before reaching an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnifyBudgetExceeded;

/// [`unify`] with every node it visits or copies paid for out of `work`.
///
/// Same answers as `unify`. It differs in cost: the substitution is copied once
/// and then extended in place, and the occurs-check looks at each variable once.
/// Terms that share bindings can be exponentially larger than the program that
/// describes them, so a caller that must finish needs the walk itself to stop;
/// checking the size of the inputs first is not enough.
pub fn unify_within(
    a: &Term,
    b: &Term,
    subst: &Substitution,
    work: &mut u64,
) -> Result<Option<Substitution>, UnifyBudgetExceeded> {
    let mut out = subst.clone();
    let unified = Metered {
        subst: &mut out,
        work,
    }
    .unify(a, b)?;
    Ok(unified.then_some(out))
}

/// The state of one [`unify_within`] call.
struct Metered<'a> {
    subst: &'a mut Substitution,
    work: &'a mut u64,
}

impl Metered<'_> {
    fn spend(&mut self, amount: usize) -> Result<(), UnifyBudgetExceeded> {
        *self.work = self
            .work
            .checked_sub(amount as u64)
            .ok_or(UnifyBudgetExceeded)?;
        Ok(())
    }

    /// Pay for copying `term` as written, stopping as soon as the money does.
    fn pay_for_copy(&mut self, term: &Term) -> Result<(), UnifyBudgetExceeded> {
        let mut stack = vec![term];
        while let Some(term) = stack.pop() {
            self.spend(term.node_weight())?;
            if let Term::Compound { args, .. } = term {
                stack.extend(args);
            }
        }
        Ok(())
    }

    /// What `term` stands for. A bound variable's value lives in the
    /// substitution that is about to change, so it is copied out.
    fn resolve<'t>(&mut self, term: &'t Term) -> Result<Cow<'t, Term>, UnifyBudgetExceeded> {
        if !matches!(term, Term::Var(_)) {
            return Ok(Cow::Borrowed(term));
        }
        let value = self.subst.resolve_within(term, self.work)?.clone();
        self.pay_for_copy(&value)?;
        Ok(Cow::Owned(value))
    }

    fn unify(&mut self, a: &Term, b: &Term) -> Result<bool, UnifyBudgetExceeded> {
        self.spend(1)?;
        let a = self.resolve(a)?;
        let b = self.resolve(b)?;
        match (a.as_ref(), b.as_ref()) {
            (Term::Var(va), Term::Var(vb)) if va.id == vb.id => Ok(true),
            (Term::Var(va), _) => self.bind(va.id, b.as_ref()),
            (_, Term::Var(vb)) => self.bind(vb.id, a.as_ref()),
            (Term::Atom(x), Term::Atom(y)) | (Term::Str(x), Term::Str(y)) => {
                self.spend(x.len() / 64)?;
                Ok(x == y)
            }
            (Term::Num(x), Term::Num(y)) => Ok(x == y),
            (
                Term::Compound {
                    functor: fx,
                    args: ax,
                },
                Term::Compound {
                    functor: fy,
                    args: ay,
                },
            ) if fx == fy && ax.len() == ay.len() => {
                for (x, y) in ax.iter().zip(ay.iter()) {
                    if !self.unify(x, y)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn bind(&mut self, var_id: u64, value: &Term) -> Result<bool, UnifyBudgetExceeded> {
        let mut seen = HashSet::new();
        let mut stack = vec![value];
        while let Some(term) = stack.pop() {
            // Field by field: `stack` borrows the substitution.
            *self.work = self.work.checked_sub(1).ok_or(UnifyBudgetExceeded)?;
            match term {
                Term::Var(v) if v.id == var_id => return Ok(false),
                Term::Var(v) => {
                    if seen.insert(v.id) {
                        stack.extend(self.subst.bindings.get(&v.id));
                    }
                }
                Term::Compound { args, .. } => stack.extend(args),
                _ => {}
            }
        }
        self.pay_for_copy(value)?;
        self.subst.bindings.insert(var_id, value.clone());
        Ok(true)
    }
}

/// First-order unification with occurs-check.
///
/// Returns `Some(new_substitution)` if the two terms can be made
/// syntactically equal under some extension of `subst`, or `None` if they
/// cannot.
///
/// ## Cases
///
/// - **Two variables**: bind one to the other (the left variable binds
///   to the right one regardless of ids; deterministic in argument order).
/// - **Variable and non-variable**: bind the variable to the term,
///   provided it does not occur inside the term (occurs-check).
/// - **Two atoms / numbers / strings**: succeed iff equal.
/// - **Two compounds**: same functor, same arity, recursively unify
///   each argument pair.
/// - **Anything else**: fail.
///
/// Numbers do *not* cross variants: `1` and `1.0` do not unify. This
/// matches Prolog's `=/2` behaviour.
pub fn unify(a: &Term, b: &Term, subst: &Substitution) -> Option<Substitution> {
    let a = subst.walk(a);
    let b = subst.walk(b);

    match (a, b) {
        // Same variable on both sides — already equal under this substitution.
        (Term::Var(va), Term::Var(vb)) if va.id == vb.id => Some(subst.clone()),

        // Variable on the left — bind it (after occurs-check) to the right.
        (Term::Var(va), other) => {
            if subst.occurs(va.id, &other) {
                None
            } else {
                Some(subst.extend(va.id, other))
            }
        }

        // Variable on the right — symmetric to the previous case.
        (other, Term::Var(vb)) => {
            if subst.occurs(vb.id, &other) {
                None
            } else {
                Some(subst.extend(vb.id, other))
            }
        }

        // Ground equalities.
        (Term::Atom(x), Term::Atom(y)) if x == y => Some(subst.clone()),
        (Term::Num(x), Term::Num(y)) if x == y => Some(subst.clone()),
        (Term::Str(x), Term::Str(y)) if x == y => Some(subst.clone()),

        // Compound terms: same functor and arity, recurse.
        (
            Term::Compound {
                functor: fx,
                args: ax,
            },
            Term::Compound {
                functor: fy,
                args: ay,
            },
        ) if fx == fy && ax.len() == ay.len() => {
            let mut s = subst.clone();
            for (xi, yi) in ax.iter().zip(ay.iter()) {
                {
                    let next = unify(xi, yi, &s)?;
                    s = next
                }
            }
            Some(s)
        }

        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Inline unit tests — focused on each public surface in isolation
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atom_displays_as_its_name() {
        assert_eq!(atom("homer").to_string(), "homer");
    }

    #[test]
    fn int_and_float_are_distinct_terms() {
        let a = int(1);
        let b = float(1.0);
        assert_ne!(a, b);
        assert_eq!(a.to_string(), "1");
        assert_eq!(b.to_string(), "1");
    }

    #[test]
    fn strings_display_with_quotes() {
        assert_eq!(string("hello world").to_string(), "\"hello world\"");
    }

    #[test]
    fn exact_display_is_a_superset_of_f64_output() {
        use bignum_core::BigDecimal;
        use std::str::FromStr;
        let exact = |s: &str| Number::Exact(BigDecimal::from_str(s).unwrap());
        // ≤ 17 significant digits: render the f64 canonical form, byte-for-byte what the value
        // showed before literals were stored exactly — trailing zeros normalize away, extreme
        // magnitudes use scientific notation.
        assert_eq!(exact("20.180").to_string(), "20.18");
        assert_eq!(exact("2.54").to_string(), "2.54");
        assert_eq!(exact("0.3048").to_string(), "0.3048");
        assert_eq!(exact("100").to_string(), "100");
        // Extreme magnitudes render exactly as the corresponding `f64` would (the whole point of
        // the ≤17-digit branch: `Exact` and `Float` print the same string for any f64-sized value).
        assert_eq!(
            exact("6.62607015e-34").to_string(),
            format!("{}", 6.62607015e-34_f64)
        );
        assert_eq!(
            exact("6.02214076e23").to_string(),
            format!("{}", 6.02214076e23_f64)
        );
        // > 17 significant digits: every exact digit prints (this is the NX-2 win).
        let pi = "3.141592653589793238462643383279502884197";
        assert_eq!(exact(pi).to_string(), pi);
    }

    #[test]
    fn fresh_variables_have_distinct_ids() {
        let x = var("X");
        let y = var("X"); // same display name, different identity
        assert_ne!(x.id, y.id);
        assert_ne!(x, y);
    }

    #[test]
    fn compound_displays_in_functional_form() {
        let t = compound("father", vec![atom("homer"), atom("bart")]);
        assert_eq!(t.to_string(), "father(homer, bart)");
    }

    #[test]
    fn logic_list_uses_cons_cell_encoding() {
        let l = logic_list(vec![atom("a"), atom("b")]);
        // .(a, .(b, []))
        assert_eq!(l.to_string(), ".(a, .(b, []))");
    }

    #[test]
    fn unify_two_identical_atoms_succeeds_without_new_bindings() {
        let s = unify(&atom("a"), &atom("a"), &Substitution::empty()).unwrap();
        assert_eq!(s, Substitution::empty());
    }

    #[test]
    fn unify_two_different_atoms_fails() {
        assert!(unify(&atom("a"), &atom("b"), &Substitution::empty()).is_none());
    }

    #[test]
    fn unify_variable_with_atom_binds_it() {
        let x = var("X");
        let s = unify(
            &Term::Var(x.clone()),
            &atom("homer"),
            &Substitution::empty(),
        )
        .unwrap();
        assert_eq!(s.walk_var(&x), atom("homer"));
    }

    #[test]
    fn unify_compound_unifies_argument_pairs() {
        // father(homer, X) ?= father(homer, bart) -> X = bart
        let x = var("X");
        let query = compound("father", vec![atom("homer"), Term::Var(x.clone())]);
        let fact = compound("father", vec![atom("homer"), atom("bart")]);
        let s = unify(&query, &fact, &Substitution::empty()).unwrap();
        assert_eq!(s.walk_var(&x), atom("bart"));
    }

    #[test]
    fn unify_fails_on_mismatched_functor() {
        let a = compound("p", vec![atom("x")]);
        let b = compound("q", vec![atom("x")]);
        assert!(unify(&a, &b, &Substitution::empty()).is_none());
    }

    #[test]
    fn unify_fails_on_mismatched_arity() {
        let a = compound("p", vec![atom("x")]);
        let b = compound("p", vec![atom("x"), atom("y")]);
        assert!(unify(&a, &b, &Substitution::empty()).is_none());
    }

    #[test]
    fn unify_int_and_float_does_not_succeed() {
        assert!(unify(&int(1), &float(1.0), &Substitution::empty()).is_none());
    }

    #[test]
    fn occurs_check_on_a_deep_term_does_not_copy_it_per_level() {
        let heavy = "a".repeat(500_000);
        let mut deep = atom("end");
        for _ in 0..400 {
            deep = compound("f", vec![atom(&heavy), deep]);
        }
        let started = std::time::Instant::now();
        let x = Term::Var(var("X"));
        assert!(unify(&x, &deep, &Substitution::empty()).is_some());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn long_names_and_numbers_weigh_by_their_size() {
        let long = "v".repeat(6_400);
        assert!(Term::Var(var(&long)).node_weight() > 100);
        let digits: bignum_core::BigDecimal = "7".repeat(3_000).parse().unwrap();
        assert!(Term::Num(Number::Exact(digits)).node_weight() > 10);
    }

    #[test]
    fn following_a_binding_chain_is_paid_per_link() {
        let vars: Vec<LogicVar> = (0..11).map(|_| var("X")).collect();
        let mut subst = Substitution::empty();
        for pair in vars.windows(2) {
            subst = subst.extend(pair[0].id, Term::Var(pair[1].clone()));
        }
        let first = Term::Var(vars[0].clone());
        let mut work = 10;
        assert!(subst.resolve_within(&first, &mut work).is_ok());
        assert_eq!(work, 0);
        assert!(subst.resolve_within(&first, &mut work).is_err());
    }

    #[test]
    fn metered_unify_answers_as_unify_does() {
        let (x, y) = (var("X"), var("Y"));
        let (vx, vy) = (Term::Var(x.clone()), Term::Var(y.clone()));
        let cases = [
            (vx.clone(), atom("a")),
            (atom("a"), atom("b")),
            (vx.clone(), vy.clone()),
            (
                compound("f", vec![vx.clone(), atom("b")]),
                compound("f", vec![atom("a"), vy.clone()]),
            ),
            (
                compound("f", vec![vx.clone(), vx.clone()]),
                compound("f", vec![atom("a"), atom("b")]),
            ),
            (vx.clone(), compound("f", vec![vx.clone()])),
            (
                compound("f", vec![vx.clone(), vy.clone()]),
                compound("f", vec![vy.clone(), compound("g", vec![vx.clone()])]),
            ),
        ];
        for (a, b) in cases {
            let mut work = 1_000;
            assert_eq!(
                unify_within(&a, &b, &Substitution::empty(), &mut work),
                Ok(unify(&a, &b, &Substitution::empty())),
                "{a} {b}"
            );
        }
        let mut work = 1;
        let pair = compound("f", vec![atom("a"), atom("b")]);
        assert_eq!(
            unify_within(&pair, &pair, &Substitution::empty(), &mut work),
            Err(UnifyBudgetExceeded)
        );
    }

    #[test]
    fn occurs_check_prevents_cyclic_binding() {
        // X = f(X) must fail under the occurs-check
        let x = var("X");
        let cyclic = compound("f", vec![Term::Var(x.clone())]);
        assert!(unify(&Term::Var(x.clone()), &cyclic, &Substitution::empty()).is_none());
    }

    #[test]
    fn unify_two_variables_makes_them_equal() {
        let x = var("X");
        let y = var("Y");
        let s = unify(
            &Term::Var(x.clone()),
            &Term::Var(y.clone()),
            &Substitution::empty(),
        )
        .unwrap();
        // Whatever the representative is, the two variables now walk to
        // the same term.
        assert_eq!(s.walk_var(&x), s.walk_var(&y));
    }

    #[test]
    fn substitution_extend_does_not_mutate_original() {
        let s0 = Substitution::empty();
        let s1 = s0.extend(0, atom("a"));
        assert!(s0.bindings.is_empty());
        assert_eq!(s1.bindings.len(), 1);
    }

    #[test]
    fn walk_through_chained_bindings_reaches_root() {
        // X -> Y -> homer
        let x = var("X");
        let y = var("Y");
        let s = Substitution::empty()
            .extend(x.id, Term::Var(y.clone()))
            .extend(y.id, atom("homer"));
        assert_eq!(s.walk_var(&x), atom("homer"));
    }
}
