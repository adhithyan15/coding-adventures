//! # Lowering — AST → KnowledgeBase + queries.
//!
//! Translates the AST produced by [`crate::parser`] into a
//! `logic-engine` [`KnowledgeBase`] populated with [`Fact`],
//! [`PriorClause`], [`ContributionClause`], and
//! [`JointContributionClause`] entries. Queries appear in the
//! returned [`LoweredProgram::queries`] vector in source order; the
//! caller decides whether to run them via
//! [`logic_engine::search`] and what to do with the results.
//!
//! ## What the lowerer enforces beyond the parser
//!
//! - At most one `prior` per conclusion. Two priors for the same
//!   atom is a [`LowerError::DuplicatePrior`] (mirroring the
//!   engine's `KbError::ConflictingPriors`, but caught at lowering
//!   time so the diagnostic carries surface line/col).
//! - Author annotations (`@key(value)`, ADJ-ANNOTATIONS) are copied into
//!   `Provenance::annotations` and never read: no default, ordering or
//!   propagation. Their size is bounded before anything is stored.
//! - `source` may appear at most once per statement; multiple
//!   `source` annotations are a [`LowerError::DuplicateAnnotation`].

use logic_core::{
    atom as core_atom, compound, int as core_int, var as core_var, LogicVar, Number as CoreNumber,
    Term as CoreTerm,
};
use logic_engine::{
    compute, BodyLiteral, Citation, CmpOp as EngineCmpOp, ComputationId, ComputationScope,
    ComputeExpr, ComputeOp, ContentHash, ContributionClause, DerivationNode, ExactRational, Fact,
    FactId, JointContributionClause, KbError, KnowledgeBase, PredicateContributionClause,
    PriorClause, Priority, Provenance, Rule, UncertaintyMarker,
};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::ast::{
    AggOp, Annotation, ArithOp, BinFn, CmpOp, Define, DefineKind, Evidence, ExprAst, FormulaDef,
    FormulaPrecondition, NamedFn, NumLit, OptDir, Program, RelOp, SmAction, SmGuard, Statement,
    SymbolicDef, Term as AstTerm,
};
use crate::BindingOrigin;

/// One lowered constraint: `lhs <op> rhs`, with both sides kept as
/// **unevaluated** [`ComputeExpr`] trees (they reference symbols the solver
/// will assign, so they cannot be computed yet — that is the solver's job in
/// track B2).
#[derive(Debug, Clone, PartialEq)]
pub struct LoweredConstraint {
    pub lhs: ComputeExpr,
    pub op: RelOp,
    pub rhs: ComputeExpr,
}

/// The typed constraint system a program builds from its `symbol` /
/// `constrain` / `solve for` / `check` statements (ADJ constraints track B).
/// Track B1 builds and exposes it; the solver backends are wired in B2.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConstraintSystem {
    /// Declared unknowns: `(name, sort)`, where `sort` is a dimensional sort
    /// term (`scalar`, `money(usd)`, …).
    pub symbols: Vec<(String, CoreTerm)>,
    /// The asserted (in)equalities.
    pub constraints: Vec<LoweredConstraint>,
    /// The unknowns a `solve for { … }` asked to solve.
    pub solve_for: Vec<String>,
    /// Whether a `check` (feasibility query) was requested.
    pub check: bool,
    /// An optional `minimize`/`maximize` objective (ADJ constraints track C2):
    /// `(direction, objective expression)`. The expression is kept unevaluated
    /// (it mentions the symbols the LP solver will assign).
    pub objective: Option<(OptDir, ComputeExpr)>,
}

impl ConstraintSystem {
    /// `true` iff the program declared no constraint machinery at all (the
    /// common case for a pure prior/contributes rulebook).
    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
            && self.constraints.is_empty()
            && self.solve_for.is_empty()
            && !self.check
            && self.objective.is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LowerError {
    DuplicatePrior {
        conclusion_name: String,
    },
    DuplicateAnnotation {
        name: String,
    },
    /// An annotation broke a size bound (ADJ-ANNOTATIONS section 3). The
    /// offending key or value is deliberately NOT carried: it is author text
    /// that may hold sensitive input, and it may be very large.
    AnnotationBound {
        bound: AnnotationBound,
    },
    /// A `quote … at … snapshot …` pin (RS-4 PR-D4, §E.3.1) was malformed: the
    /// snapshot was not a 64-char SHA-256 hex, or the quoted text carried no
    /// visible content to anchor. Fail-closed — a malformed pin is a compile
    /// error, never a half-built `Verbatim` span the verifier would then reject.
    MalformedQuotePin {
        reason: &'static str,
    },
    EngineRejected {
        detail: String,
    },
    /// A `prior <p>` whose probability is not in the open interval
    /// `(0.0, 1.0)`. The engine's `PriorClause::from_probability`
    /// asserts this; we catch it at lowering time so a malformed
    /// rulebook produces a clean diagnostic instead of a process panic.
    InvalidProbability {
        value: f64,
    },
    /// A `contributes <lr>` / `interacts <lr>` whose likelihood ratio is
    /// not strictly positive and finite. LR is a ratio of probabilities,
    /// so `lr <= 0` (or non-finite) is a modeller error — rejected here
    /// rather than panicking in `from_lr`.
    InvalidLikelihoodRatio {
        value: f64,
    },
    /// A `rule { … priority: <tier> }` whose tier is not one of the named
    /// [`Priority`] levels (`default` | `specific` | `authoritative` | `mandatory`).
    /// Caught at lowering so a typo produces a clean diagnostic, not a silent default.
    UnknownPriorityTier {
        tier: String,
    },
    /// A rule uses a variable in its head or under `not` that no positive body
    /// literal binds, so the rule has no definite meaning. See `safety`.
    UnsafeVariable {
        variable: String,
        /// `"head"` or `"negated literal"`.
        position: &'static str,
        rule_head: String,
    },
    /// A predicate depends on its own negation (a cycle through `not`), so the
    /// program is not stratified. `predicate` has a rule negating `negated`,
    /// and `negated` depends back on `predicate`.
    NegationCycle {
        predicate: String,
        negated: String,
    },
    /// A `let <name> = <expr>` whose formula could not be evaluated (an
    /// unknown slot, division by zero, an empty aggregation, …). Carries
    /// the engine's [`logic_engine::ComputeError`] rendered for the audit.
    ComputationFailed {
        name: String,
        detail: String,
    },
    BindingOriginMismatch {
        detail: String,
    },
    /// A finding / hypothesis term used in a clause is not `define`d in the
    /// program's dictionary (MYCIN-2026 closed-vocabulary enforcement).
    /// `expected` is the role the term was used in (`"finding"`/`"hypothesis"`).
    UndefinedTerm {
        name: String,
        expected: &'static str,
    },
    /// A finding term used a value outside its declared `values [...]` domain.
    ValueNotInDomain {
        functor: String,
        value: String,
        domain: Vec<String>,
    },
    /// A `use <name>` (M2) named a dictionary that the program never declared.
    UndefinedDictionary {
        name: String,
    },
    /// A `rulebook` nested inside another `rulebook` (MYCIN-2026 M2). A rulebook
    /// is a *flat* container; nested rulebooks have no defined
    /// vocabulary-scoping semantics, so they are rejected cleanly rather than
    /// silently mis-scoped. (Also caps `flatten_clauses` recursion at one level,
    /// closing an unbounded-recursion DoS on untrusted source.)
    NestedRulebook {
        outer: String,
        inner: String,
    },
    /// A `formula`'s body referenced a free identifier that is not one of its
    /// declared parameters (ADJ-FORMULA-LIBRARIES rung-0 parameter-scoping). A
    /// formula is a *closed* parameterized expression — every leaf must name a
    /// parameter — so a stray identifier is a clean compile error, never a silent
    /// mis-binding to some observed slot at apply time. Carries the offending
    /// formula and variable.
    FormulaFreeVariable {
        formula: String,
        variable: String,
    },
    /// Two imported formula books exported the same unqualified formula name.
    /// Silent last-writer-wins resolution would make precondition enforcement
    /// depend on import order, so duplicate exports are rejected.
    DuplicateFormula {
        formula: String,
    },
    /// A formula book declared a formula the runtime answers ITSELF, so the
    /// declared body could never be reached — and, critically, neither could its
    /// `requires` guards. That is a silent hole in the precondition contract
    /// ("every declared guard runs before its body"), so the collision is a
    /// clean compile error instead. Two layers can swallow a name:
    ///
    /// - a RUNTIME BUILT-IN ([`RUNTIME_BUILTIN_FORMULAS`]), which the `Apply`
    ///   lowering recognises before it looks a user formula up — at any arity;
    /// - an AGGREGATION KEYWORD (`sum`, `count`, `min`, `max`, `avg`) declared
    ///   with exactly ONE parameter, which the *grammar* reduces to an
    ///   `ExprAst::Agg` over a slot before lowering ever sees an application.
    ///   Only arity 1 collides, because `agg` matches one identifier argument.
    ReservedFormulaName {
        formula: String,
    },
    /// An aggregation (`sum(slot)`, `count(slot)`, …) was written in a program
    /// that also declares a FORMULA of that name, so the text is ambiguous.
    ///
    /// The grammar decides this before the formula map exists: `factor` lists
    /// `agg` before `apply`, so `sum(a)` becomes an aggregation over the slot
    /// `a` no matter what `sum` is declared to be. Where the declared formula
    /// takes one parameter that is caught at declaration
    /// ([`LowerError::ReservedFormulaName`]); where it takes two or more, the
    /// call is simply the WRONG ARITY for it, and silently aggregating was a
    /// plausible wrong number in place of the arity error — with any `requires`
    /// guard on that formula never running.
    ///
    /// Rejecting the aggregation keeps the two readings from depending on which
    /// grammar alternative happened to match first. Carries the keyword and the
    /// slot so the message can suggest renaming one of the two.
    AggregationShadowsFormula {
        keyword: String,
        slot: String,
    },
    /// Two `table` blocks in one program declare the same name.
    ///
    /// The registry keeps the LAST declaration, but every block's rows are
    /// lowered into the KB, and a lookup takes its goal shape — arity and key
    /// column position — from the winning block alone. So a shadowed block whose
    /// `columns` differ does not merely lose: its rows become unreachable to
    /// selection (wrong arity fails to unify; a reordered key column reads a
    /// non-numeric cell and is skipped), and the lookup answers from a subset of
    /// the relation while citing it confidently. Two same-named tables are a
    /// naming collision, not a merge.
    DuplicateTable {
        table: String,
    },
    /// Two rows of a table used as a `range`/`interpolated`/`nearest` lookup
    /// share a breakpoint in the key column, so the interval they define has two
    /// different answers. Selection would pick whichever row enumeration reached
    /// first and drop the other — including its citation — without a word.
    /// Carries the two row indices so the table can be fixed at the source.
    LookupDuplicateKey {
        table: String,
        column: String,
        rows: (usize, usize),
    },
    /// A formula declared a precondition predicate outside the lowerer's closed,
    /// typed execution set.
    FormulaUnknownPrecondition {
        formula: String,
        predicate: String,
    },
    /// A known precondition predicate received the wrong number of arguments.
    FormulaPreconditionArity {
        formula: String,
        predicate: String,
        expected: usize,
        got: usize,
    },
    /// The first precondition execution slice accepts arithmetic expressions
    /// over parameters, but not nested formula/built-in applications. Reject
    /// these explicitly rather than lowering an application to a poisoned slot
    /// and misreporting a malformed guard as unresolved input.
    FormulaPreconditionApplicationUnsupported {
        formula: String,
        predicate: String,
    },
    /// Internal control-flow carrier for a valid formula application that is
    /// outside its declared domain. The top-level lowerer catches this and emits
    /// a structured [`FormulaAbstention`] instead of failing compilation.
    FormulaPreconditionAbstained {
        abstention: Box<FormulaAbstention>,
    },
    /// A shipped `formula` carried no `source` (the provenance-required lint,
    /// mirroring the recall-library adversarial write gate). A formula is a *claim
    /// about the world* ("BMI is mass ÷ height²") and may not enter a library
    /// unsourced — humans correct provenance, they do not author formulas by fiat.
    FormulaMissingProvenance {
        formula: String,
    },
    /// A `? name(args)` applied a `formula` whose argument was neither a plain
    /// identifier (bind a parameter to a like-named slot) nor a number literal.
    /// A compound / variable argument has no meaning as a formula binding at
    /// rung-0, so it is rejected rather than silently mis-applied.
    FormulaBadArgument {
        formula: String,
    },
    /// An exact literal participating in a guarded formula could not cross the
    /// compute layer's labeled `f64` boundary without changing value. Reject it
    /// rather than making a guard decision or publishing a rounded result.
    FormulaArgumentPrecisionLoss {
        formula: String,
        parameter: String,
    },
    /// A formula application `name(args)` in an expression named a formula that is
    /// not registered by any imported `formulabook` (ADJ-RULE-SUBSTRATE RS-1). A
    /// bare `IDENT` with no parentheses is an ordinary slot reference and does NOT
    /// reach here; only an `IDENT(...)` application whose callee is unknown does.
    /// Distinct from the aggregation/built-in-call paths (`sum(slot)`, `\sin(x)`),
    /// which are recognised earlier — so an unknown *formula* is a clean, specific
    /// diagnostic, never confused with a mistyped aggregation.
    FormulaUnknown {
        name: String,
    },
    /// A formula application supplied the wrong number of arguments for the named
    /// formula (ADJ-RULE-SUBSTRATE RS-1). Carries the formula, the arity it
    /// declares, and the count it was applied with.
    FormulaArity {
        formula: String,
        expected: usize,
        got: usize,
    },
    /// A formula application expanded deeper than [`FORMULA_MAX_APPLY_DEPTH`]
    /// (ADJ-RULE-SUBSTRATE RS-1). A self- or mutually-recursive formula
    /// (`formula f(x) = f(x)`) would otherwise expand forever; the depth guard
    /// turns it into this clean, typed error — the compute analogue of the
    /// resolver's recursion guard — so the process abstains with a reason instead
    /// of hanging or overflowing the stack. Carries the depth limit reached.
    FormulaRecursionTooDeep {
        formula: String,
        limit: usize,
    },
    /// A formula application expanded into more than [`FORMULA_MAX_EXPANSION_NODES`]
    /// total AST nodes (ADJ-RULE-SUBSTRATE RS-1). **Depth alone cannot bound size:**
    /// a body that references a parameter more than once (`formula g(x) = x * x`)
    /// duplicates the bound argument subtree on every substitution, so a chain of
    /// such formulas (`pᵢ(x) = pᵢ₋₁(x) * pᵢ₋₁(x)`) grows the expanded expression as
    /// `2ⁿ` while the recursion depth grows only linearly — the depth guard never
    /// fires and the process OOMs. This node budget is charged on every substituted
    /// / emitted node and bails BEFORE the exponential tree is materialised, turning
    /// an adversarial formulabook into a clean, fast, typed error. The cap is
    /// generous for any legitimate composed formula (a handful of applications) yet
    /// a tiny fraction of the blow-up. Carries the node limit reached.
    FormulaExpansionTooLarge {
        limit: usize,
    },
    /// A single expression nested deeper than [`FORMULA_MAX_NODE_DEPTH`] AST levels
    /// (ADJ-RULE-SUBSTRATE RS-1). Distinct from [`FormulaExpansionTooLarge`], which
    /// bounds total *size*: a left-leaning operator spine (`x + 0 + 0 + … + 0`, a
    /// thousand terms) is small in nodes-per-level but arbitrarily DEEP, and the
    /// recursive expansion/substitution walkers descend it frame-for-frame. Without a
    /// depth bound a crafted deep spine overflows the native stack (an abort, not a
    /// catchable error) before the node budget — which only trips at the BOTTOM of the
    /// descent — ever fires. This guard caps walker recursion at [`FORMULA_MAX_NODE_DEPTH`]
    /// (the stack-safe bound `adapter` uses for the same reason), so a pathological
    /// spine is a clean, typed error long before it can exhaust the stack. It never
    /// rejects a legitimate expression: those are a handful of levels deep, and
    /// anything past the evaluator's own `MAX_EVAL_DEPTH` it would reject anyway.
    /// Carries the depth limit reached.
    FormulaNestingTooDeep {
        limit: usize,
    },
    /// A `table` row's cell count did not match the table's declared `columns`
    /// (ADJ-TABLES RS-5). A table's arity is fixed by its `columns` clause; a row
    /// of a different length would lower to a relation of the wrong arity (and so
    /// never match a lookup, or silently shadow a real one), so it is a clean
    /// compile error instead. Carries the table name, the declared column count,
    /// the offending row's index (0-based), and its actual cell count.
    TableArity {
        table: String,
        expected: usize,
        row: usize,
        got: usize,
    },
    /// A shipped `table` carried no `source` (the provenance-required lint, shared
    /// with `formula`/`relate`). A table asserts facts about the world — the very
    /// reason it is a first-class construct is to be the auditable home for a
    /// *cited* published table — so it may not enter a library unsourced. Carries
    /// the table name.
    TableMissingProvenance {
        table: String,
    },
    /// A `table` declared zero `columns` (ADJ-TABLES RS-5). A table with no columns
    /// has no arity and no lookup key; it is almost certainly a mistake, so it is
    /// rejected rather than lowered to a stream of nullary facts. Carries the name.
    TableNoColumns {
        table: String,
    },
    /// A `? lookup <table> …` named a table that was never declared (ADJ-TABLES
    /// RS-5c). A range lookup reads a specific `table` as a step function; an
    /// unknown name would silently abstain forever, so it is a clean compile
    /// error. Carries the referenced name.
    LookupUnknownTable {
        table: String,
    },
    /// A `? lookup <table> <col> …` named a `col` that is not one of the table's
    /// declared `columns` (ADJ-TABLES RS-5c) — either the key column or the
    /// `give` value column. Carries the table and the offending column name.
    LookupUnknownColumn {
        table: String,
        column: String,
    },
    /// A range lookup's key column holds a non-numeric cell (ADJ-TABLES RS-5c). A
    /// `range` lookup compares the query value against the key column with the
    /// exact numeric comparators, so every key cell must be a number; an atom or
    /// string key is meaningless for a step function. Carries the table, the key
    /// column, and the offending row index (0-based).
    LookupNonNumericKeyColumn {
        table: String,
        column: String,
        row: usize,
    },
    /// An `interpolated` lookup's VALUE column holds a non-numeric cell (ADJ-TABLES
    /// RS-5d). `mode interpolated` computes `v0 + (v1−v0)·(q−k0)/(k1−k0)` between the
    /// two bracketing rows, so the `give` column must be a number in every row — you
    /// cannot interpolate a category label. (A `range` lookup returns the cell
    /// verbatim, so it imposes no such requirement; this check is interpolation-only.)
    /// Carries the table, the value column, and the offending row index (0-based).
    LookupNonNumericValueColumn {
        table: String,
        column: String,
        row: usize,
    },
    /// A lookup named a `mode` that is not a recognized tactic at all (ADJ-TABLES
    /// RS-5c/RS-5d/RS-5f). The valid modes are `range` (bracket / step function),
    /// `interpolated` (linear between breakpoints), and `nearest` (closest key /
    /// nearest-neighbour); all three are built. Carries the unrecognized mode.
    LookupUnknownMode {
        mode: String,
    },
    /// An `import "<path>"` survived to lowering (MYCIN-2026 M3). Imports must be
    /// resolved by [`crate::resolve`] *before* `lower` runs — reaching here means
    /// the caller used `compile` directly on a program that still has imports,
    /// instead of the import-resolving entry point. Rejected so an `import` is
    /// never silently dropped.
    UnresolvedImport {
        path: String,
    },
    /// A `statemachine` had no `initial <state>` clause, or its initial-state name
    /// was empty (ADJ-STATEMACHINE §2 `SmMissingInitial`). The grammar requires the
    /// clause syntactically; this catches a degenerate/empty name defensively so a
    /// machine can never lower without a well-formed entry state. Carries the name.
    SmMissingInitial {
        machine: String,
    },
    /// A `statemachine` declared no `exit when … yield …` (ADJ-STATEMACHINE §2
    /// `SmMissingExit`). A machine must be able to terminate on a *criterion*, not
    /// only on the step budget, so at least one exit is required. Carries the name.
    SmMissingExit {
        machine: String,
    },
    /// A `statemachine`'s `budget N steps` had `N < 1` (ADJ-STATEMACHINE §2
    /// `SmBudgetNotPositive`). The step budget is the termination guarantee — a
    /// zero (or non-integer, folded to zero at adapt time) budget could never make
    /// progress — so it must be strictly positive. Carries the name.
    SmBudgetNotPositive {
        machine: String,
    },
    /// A `statemachine`'s `initial <s>` or a `transition … to <s'>` named a state
    /// that is not declared (ADJ-STATEMACHINE §2 `SmUnknownState`). Every control-
    /// flow target must resolve to a `state`, else the driver would jump to a
    /// non-existent node. Carries the machine name and the offending state name.
    SmUnknownState {
        machine: String,
        state: String,
    },
    /// A shipped `statemachine` carried no `source` (ADJ-STATEMACHINE §2
    /// `SmMissingProvenance`) — the same provenance-required lint `formula` /
    /// `relate` / `table` enforce. A machine encodes a procedure asserted about the
    /// world, so it may not enter a library unsourced. Carries the machine name.
    SmMissingProvenance {
        machine: String,
    },
    /// An `argument` inference's `from` list named a premise/inference that no earlier
    /// element in the same argument binds (ADJ-ARGUMENT-IR §2.3). A reference must
    /// resolve to a prior `name`, or the inference's body would cite nothing. Carries
    /// the argument name and the dangling reference.
    ArgUnknownReference {
        argument: String,
        reference: String,
    },
    /// Two elements of the same `argument` share a `name` (ADJ-ARGUMENT-IR §2.1). Names
    /// are the handles `from` references resolve against, so they must be unique within
    /// the argument. Carries the argument name and the duplicated name.
    ArgDuplicateName {
        argument: String,
        name: String,
    },
    /// An `argument` element (a premise or an inference) carried no `source` — the
    /// structural grounding gate (ADJ-ARGUMENT-IR §3, ADR-3). A shipped argument must be
    /// *sourced*: every premise cites the bytes it is read from, and every inference cites
    /// its warrant. This mirrors the "must be sourced" lint `table`/`statemachine`/
    /// `formula` enforce, and is the precondition for the ADR-4 byte-anchor re-check.
    /// Carries the argument name and the un-sourced element's name.
    ArgMissingProvenance {
        argument: String,
        element: String,
    },
    /// Two `symbolic` clauses (ADJ-FORMULA-LIBRARIES FL-10) declared the same name.
    /// Mirrors [`LowerError::DuplicateFormula`] — last-writer-wins would make which
    /// equation actually runs depend on import order.
    DuplicateSymbolic {
        symbolic: String,
    },
    /// A `symbolic … for <var>` named a solve-for target that also appears in its
    /// own parameter list. Rung-0 is bind-then-solve: every PARAMETER is a
    /// caller-supplied known, and the target is the one unknown solved FROM them —
    /// a name cannot be both.
    SymbolicTargetIsParameter {
        symbolic: String,
        variable: String,
    },
    /// A `symbolic` clause's `{ lhs == rhs }` referenced a free identifier that is
    /// neither one of its declared parameters nor its own solve-for target
    /// (mirrors [`LowerError::FormulaFreeVariable`]).
    SymbolicFreeVariable {
        symbolic: String,
        variable: String,
    },
    /// A `symbolic` clause's equation applied a `formula` (ADJ-FORMULA-LIBRARIES
    /// rung-0 composition). Out of scope for the CAS-wiring rung-0 (see
    /// ADJ-FORMULA-LIBRARIES §3D): the equation solver reasons over `+ − × ÷`
    /// only, never over an unexpanded formula application.
    SymbolicApplicationUnsupported {
        symbolic: String,
    },
    /// A shipped `symbolic` carried no `source` (the provenance-required lint,
    /// shared with `formula`/`table`/`statemachine`/`argument`).
    SymbolicMissingProvenance {
        symbolic: String,
    },
    /// A `? name(args)` applied a `symbolic` whose argument was neither a plain
    /// identifier nor a number literal (mirrors [`LowerError::FormulaBadArgument`]).
    SymbolicBadArgument {
        symbolic: String,
    },
    /// A `symbolic` application supplied the wrong number of arguments for its
    /// declared parameter list (mirrors [`LowerError::FormulaArity`]).
    SymbolicArity {
        symbolic: String,
        expected: usize,
        got: usize,
    },
    /// A bound (non-target) sub-expression of a `symbolic` equation did not
    /// evaluate to an exact rational — e.g. it crossed a labeled-lossy `f64`
    /// boundary (a transcendental call). Rung-0's linear extraction requires
    /// every coefficient to be exact, since [`cas_solve::solve_linear`] solves
    /// over ℚ, not over floating point.
    SymbolicNotExact {
        symbolic: String,
    },
    /// A `symbolic` clause's target appears in a position the rung-0 linear
    /// extractor does not support: multiplied/divided by an expression that
    /// itself contains the target (e.g. `resistance * resistance`), or inside an
    /// unsupported operator (anything beyond `+ − × ÷` once the target is in
    /// play). Carries the symbolic's name; rung-0 is deliberately linear-only —
    /// see ADJ-FORMULA-LIBRARIES §3D for why quadratic+ solving is a later rung.
    SymbolicNonLinear {
        symbolic: String,
    },
    /// Exact-rational arithmetic while extracting a `symbolic` clause's linear
    /// coefficients exceeded the engine's size guard
    /// ([`logic_engine::ExactRational::add`]/`sub`/`mul`/`div` all return `None`
    /// past it), or the final coefficient could not be narrowed to the `i64`
    /// pair [`cas_solve::Frac`] requires. A DoS/overflow backstop, not expected
    /// to trip on any real curriculum equation.
    SymbolicCoefficientOverflow {
        symbolic: String,
    },
    /// A `symbolic` clause's underlying [`cas_solve::solve_linear_system`] call
    /// (reached via `symbolic_vm::VM::eval` dispatching to
    /// `crate::symbolic_backend::RungZeroBackend`'s `Solve` handler) returned no
    /// unique solution for the bound parameter values — a SINGULAR system,
    /// which covers two distinct algebraic cases this API cannot tell apart:
    /// no value of the target satisfies the equation (e.g. `0 == 5`), or EVERY
    /// value does (the target cancelled out entirely, e.g. `x == x`). Either
    /// way, rung-0 (which always reports exactly one answer) has nothing single
    /// to bind — a clean abstention-shaped error, never a silently wrong
    /// answer.
    SymbolicUnsolvable {
        symbolic: String,
    },
    /// A `symbolic` clause's underlying [`cas_solve::solve_linear_system`] call
    /// produced a solution [`symbolic_ir::IRNode`] variant the rung-0 bridge does
    /// not translate back to an ADJ literal (only `Integer`/`Rational` are — the
    /// linear closed form never produces anything else, so this is defensive,
    /// not reachable from any real equation).
    SymbolicUnsupportedSolutionShape {
        symbolic: String,
    },
    /// A `symbolic` clause's solve-for target is ALSO already bound (an
    /// observed fact or an earlier derived value) at apply time. The target is
    /// the one unknown the equation solves FOR — a program that both
    /// `observe`s it and asks the clause to solve for it is contradictory
    /// intent, not a case to silently pick a side on (§3D step 1).
    SymbolicTargetAlreadyBound {
        symbolic: String,
        variable: String,
    },
}

/// A formula application declined because a declared domain requirement failed
/// or could not be resolved from the available facts.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaAbstention {
    /// The derived binding or query answer that was withheld.
    pub name: String,
    /// The formula whose requirement stopped evaluation (possibly a nested callee).
    pub formula: String,
    pub predicate: String,
    /// Zero-based source order within the formula's `requires` clause.
    pub precondition_index: usize,
    /// The parameter named by a simple guard such as `nonzero(divisor)`.
    pub parameter: Option<String>,
    /// The evaluated argument for a false predicate. `None` means evaluation
    /// could not resolve the requirement from the current KB.
    pub actual: Option<f64>,
    /// Exact rational identity of `actual` when arithmetic stayed exact.
    pub actual_exact: Option<ExactRational>,
    pub detail: Option<String>,
    /// Ground facts consumed while evaluating the guard, preserving byte-level
    /// input provenance for the CLI and future negative-witness replay.
    pub fact_ids: Vec<FactId>,
    /// Root-first, deduplicated identities of every derived computation consumed
    /// by the guard. Empty for a direct observation or literal.
    pub computation_ids: Vec<ComputationId>,
    pub provenance: Provenance,
    /// Complete ordered guard trace accumulated before the refusal. This keeps
    /// earlier successful guards when a later direct or nested guard fails.
    pub guards: Vec<FormulaGuardTrace>,
    /// Formula applications reached before the refusal, outermost first.
    pub formula_sequence: Vec<FormulaApplicationTrace>,
}

/// One formula application reached while expanding a query body.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaApplicationTrace {
    pub formula: String,
    pub provenance: Provenance,
}

/// The runtime result of evaluating one declared formula precondition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaGuardOutcome {
    Passed,
    Failed,
    Unresolved,
}

/// Replayable runtime evidence for one executed formula precondition.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaGuardTrace {
    pub formula: String,
    pub predicate: String,
    pub precondition_index: usize,
    pub parameter: Option<String>,
    pub outcome: FormulaGuardOutcome,
    pub value: Option<f64>,
    pub exact: Option<ExactRational>,
    pub precision_loss: bool,
    pub plan: Option<ComputeExpr>,
    pub tree: Option<DerivationNode>,
    pub scope: Option<ComputationScope>,
    pub fact_ids: Vec<FactId>,
    pub computation_ids: Vec<ComputationId>,
    pub detail: Option<String>,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FormulaGuardDependencies {
    computation_ids: Vec<ComputationId>,
    fact_ids: Vec<FactId>,
}

/// Whether a direct formula query published its body computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaBodyTrace {
    Evaluated,
    WithheldPreconditionFailed,
}

/// The formula-application names the lowerer answers ITSELF, before it consults
/// the user formula map (see the `ExprAst::Apply` arm of `expand_rec`): the
/// NUM-6 precision narrowings and the NUM-6c/6d renderings.
///
/// This is the single source of truth for that set, and it is deliberately
/// public: an independent checker (`adj-formula-audit`) has to replay the same
/// built-in-versus-user-formula precedence the runtime used, and a second
/// hand-maintained copy of this list in another crate would be free to drift out
/// of agreement with the dispatch it is supposed to mirror.
///
/// Sorted, so a reader can see at a glance that nothing is duplicated.
pub const RUNTIME_BUILTIN_FORMULAS: &[&str] = &[
    "floor",
    "max",
    "min",
    "mod",
    "round_sig",
    "round_to",
    "to_currency",
    "to_percent",
    "to_scientific",
];

/// Whether `name` is answered by the runtime itself rather than by a user
/// formula. See [`RUNTIME_BUILTIN_FORMULAS`].
pub fn is_runtime_builtin_formula(name: &str) -> bool {
    RUNTIME_BUILTIN_FORMULAS.contains(&name)
}

/// Ordered runtime evidence for one direct formula query.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaExecutionTrace {
    pub export: String,
    pub formula_sequence: Vec<FormulaApplicationTrace>,
    pub guards: Vec<FormulaGuardTrace>,
    pub body: FormulaBodyTrace,
}

/// Parser-derived formula expansion used by independent execution-audit replay.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaSourceReplay {
    pub body: ExprAst,
    pub preconditions: Vec<(String, Vec<ExprAst>)>,
}

/// Bind source formula parameters without consulting runtime execution traces.
pub fn replay_formula_source(
    formula: &FormulaDef,
    arguments: &[ExprAst],
) -> Result<FormulaSourceReplay, LowerError> {
    if formula.params.len() != arguments.len() {
        return Err(LowerError::FormulaArity {
            formula: formula.name.clone(),
            expected: formula.params.len(),
            got: arguments.len(),
        });
    }
    let substitution: HashMap<String, ExprAst> = formula
        .params
        .iter()
        .cloned()
        .zip(arguments.iter().cloned())
        .collect();
    let mut preconditions = Vec::with_capacity(formula.preconditions.len());
    for precondition in &formula.preconditions {
        let mut budget = 0;
        let mut bound = Vec::with_capacity(precondition.arguments.len());
        for argument in &precondition.arguments {
            bound.push(substitute_expr(argument, &substitution, &mut budget, 0)?);
        }
        preconditions.push((precondition.predicate.clone(), bound));
    }
    let mut budget = 0;
    let effective = effective_body(formula, &mut budget, 0)?;
    let body = substitute_expr(&effective, &substitution, &mut budget, 0)?;
    Ok(FormulaSourceReplay {
        body,
        preconditions,
    })
}

/// One lowered RANGE / BRACKET lookup (ADJ-TABLES RS-5c) — the validated,
/// index-resolved form of a `? lookup <table> <key_col> = <n> mode range give
/// <value_col>` recall. The lowerer has already checked the table and columns
/// exist and that the key column is numeric, so the runtime tactic (in the CLI)
/// only has to: read the table's ground facts, convert the key cells and the
/// query value to exact rationals, select the row whose key is the greatest
/// `<= key_value`, and return its value cell **with that row's citation** (or
/// abstain when the query is below the table's domain). Nothing here is `f64`;
/// the comparison rides the engine's exact `CmpOp`/`BigRational` path.
#[derive(Debug, Clone)]
pub struct LoweredRangeLookup {
    /// The table relation's functor (also the fact functor to scan).
    pub table: String,
    /// The relation arity (= the table's column count) — the fact arity to match.
    pub arity: usize,
    /// The 0-based position of the key column among the table's columns.
    pub key_index: usize,
    /// The 0-based position of the `give` value column among the table's columns.
    pub value_index: usize,
    /// The key column's declared name (for the answer's audit trail).
    pub key_col: String,
    /// The value column's declared name (the binding name in the answer).
    pub value_col: String,
    /// The concrete query value to classify, as a ground `Num` term (exact — no
    /// digit lost) so the comparison is done on the exact numeric path.
    pub key_value: CoreTerm,
    /// The tactic named at the call site — `range` (the only mode this lowers).
    pub mode: String,
}

/// One lowered `statemachine` (ADJ-STATEMACHINE RS-3b) — the validated,
/// provenance-stamped STRUCTURE the RS-3c driver will read. Every guard/action has
/// already been lowered to the *same* engine forms the rest of the language uses
/// (a term, a `ComputeExpr`, an [`EngineCmpOp`]); no parallel evaluator is
/// introduced here, and no execution happens at lowering — the driver (§3) is a
/// later slice. The lowerer has already checked: the `initial` name and every
/// transition `target` name a declared state, there is ≥ 1 exit, the budget is
/// ≥ 1, and the `source` is non-empty.
#[derive(Debug, Clone)]
pub struct LoweredStateMachine {
    /// The machine's name (its import/addressing handle).
    pub name: String,
    /// The entry state (a declared state name).
    pub initial: String,
    /// The states, in source order.
    pub states: Vec<LoweredState>,
    /// The exit criteria, in source order (checked before transitions each step).
    pub exits: Vec<LoweredExit>,
    /// The step budget (≥ 1) — the driver's termination guarantee.
    pub budget: u64,
    /// The machine's provenance envelope (`source`/`locator`/`trust`), lowered
    /// through the shared `annotations_to_provenance`; each transition inherits it.
    pub provenance: Provenance,
}

/// One lowered state — a labelled node with its outgoing [`LoweredTransition`]s,
/// in source order (the driver's first-guard-wins selection order).
#[derive(Debug, Clone)]
pub struct LoweredState {
    pub name: String,
    pub transitions: Vec<LoweredTransition>,
}

/// One lowered transition — a guard, the target state name, and the ordered
/// actions to apply on firing.
#[derive(Debug, Clone)]
pub struct LoweredTransition {
    pub guard: LoweredGuard,
    pub target: String,
    pub actions: Vec<LoweredAction>,
}

/// One lowered exit — a guard and the (unevaluated) yield expression, lowered to a
/// [`ComputeExpr`] the driver evaluates against the KB on halt.
#[derive(Debug, Clone)]
pub struct LoweredExit {
    pub guard: LoweredGuard,
    pub yield_expr: ComputeExpr,
}

/// A lowered guard: the subject as a ground engine [`CoreTerm`], plus an optional
/// numeric comparison `(op, rhs)` with `op` an engine [`EngineCmpOp`] and `rhs` a
/// [`ComputeExpr`]. `None` is a presence guard (the subject fact must be present);
/// `Some(..)` compares the subject's value against `rhs`.
#[derive(Debug, Clone)]
pub struct LoweredGuard {
    pub subject: CoreTerm,
    pub comparison: Option<(EngineCmpOp, ComputeExpr)>,
}

/// Parser-owned identity and lowering attestation for one retained `let`.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputationBinding {
    pub origin: BindingOrigin,
    pub source_plan: ComputeExpr,
    pub source_dimension: String,
}

/// One lowered transition action (ADJ-STATEMACHINE §2). The RS-3b minimal subset
/// is `assert <term>` — lowered to the ground [`CoreTerm`] the driver adds to the
/// KB when the transition fires.
#[derive(Debug, Clone)]
pub enum LoweredAction {
    Assert(CoreTerm),
}

/// The result of lowering — a populated KB, any queries to run, and the
/// (possibly empty) constraint system the program declared.
#[derive(Debug)]
pub struct LoweredProgram {
    pub kb: KnowledgeBase,
    pub queries: Vec<CoreTerm>,
    /// Whether each query's dictionary declares its functor as a relation.
    relation_queries: Vec<bool>,
    /// The RANGE / BRACKET lookups the program declared (ADJ-TABLES RS-5c),
    /// resolved to relation + column indices + exact query value. Empty for a
    /// program with no `? lookup … mode range …`. Run by the CLI's range tactic.
    pub range_lookups: Vec<LoweredRangeLookup>,
    /// The `statemachine`s the program declared (ADJ-STATEMACHINE RS-3b), lowered
    /// to validated, provenance-stamped structures the RS-3c driver will run. Empty
    /// for a program with no `statemachine`. RS-3b lowers the structure only — no
    /// driver, no execution.
    pub state_machines: Vec<LoweredStateMachine>,
    pub constraints: ConstraintSystem,
    /// The controlled vocabulary the program declared (MYCIN-2026): the
    /// `define`d findings + hypotheses, with their surface forms. Empty for a
    /// program with no dictionary. Used by the decomposer (surface forms) and
    /// enforced at compile time.
    pub dictionary: Vec<Define>,
    /// Formula-domain refusals, in source execution order. A refusal publishes
    /// no derived value and does not make an otherwise valid program fail to compile.
    pub formula_abstentions: Vec<FormulaAbstention>,
    /// Sources of the formulas applied on a predicate gate's right-hand side.
    /// The clause keeps only their citations, so a verifier reads the quotes
    /// and snapshot pins from here.
    pub gate_formula_sources: Vec<Provenance>,
    /// Direct formula-query executions in source order. Unlike derived bindings,
    /// this records both evaluated and withheld bodies.
    pub formula_executions: Vec<FormulaExecutionTrace>,
    /// Exact parser-owned source identity for each retained computation, aligned
    /// by [`ComputationId`]. Non-`let` computations and non-import-aware callers
    /// have `None`; a withheld `let` consumes its source identity but no slot.
    pub computation_bindings: Vec<Option<ComputationBinding>>,
}

impl LoweredProgram {
    /// The query's original scope supplies its type even for a ground goal.
    pub fn query_declares_relation(&self, index: usize) -> bool {
        self.relation_queries.get(index).copied().unwrap_or(false)
    }
}

/// Lower an [`ast::Program`] to a populated KB + queries + constraint system.
pub fn lower(program: &Program) -> Result<LoweredProgram, LowerError> {
    lower_with_binding_origins(program, None)
}

pub(crate) fn lower_with_binding_origins(
    program: &Program,
    binding_origins: Option<&[BindingOrigin]>,
) -> Result<LoweredProgram, LowerError> {
    let mut kb = KnowledgeBase::new();
    // Every rule added to `kb`, kept for the static checks at the end.
    let mut rule_shapes: Vec<crate::safety::RuleShape> = Vec::new();
    let mut queries = Vec::new();
    let mut query_sources = Vec::new();
    let mut constraints = ConstraintSystem::default();
    let mut dictionary: Vec<Define> = Vec::new();
    let mut formula_abstentions = Vec::new();
    let mut gate_formula_sources = Vec::new();
    let mut formula_executions = Vec::new();
    // ADJ-ANNOTATIONS: every provenance built below is charged here first.
    let annotation_budget = AnnotationBudget::default();
    let mut binding_cursor = 0usize;
    let mut computation_bindings = HashMap::new();
    let mut unavailable_bindings: HashMap<String, FormulaAbstention> = HashMap::new();
    // ADJ-STATEMACHINE RS-3b: each `statemachine` lowers to a validated,
    // provenance-stamped structure here (no driver yet — that is RS-3c).
    let mut state_machines: Vec<LoweredStateMachine> = Vec::new();
    // ADJ-RULE-SUBSTRATE RS-1: `contributes … from <formula-app> <op> <thr>` clauses
    // whose gated LHS is a FORMULA APPLICATION are collected here and lowered in a
    // second pass, after every statement (and therefore every `observe`) has been
    // seen — see the `Evidence::Predicate` arm for why a library's branch precedes
    // its consumer's observations.
    let mut deferred_formula_predicates: Vec<DeferredFormulaPredicate> = Vec::new();

    // Flatten rulebooks (MYCIN-2026 M2): a `rulebook <name> { … }` is a named
    // container whose clauses lower into the KB exactly as if written at top
    // level — the name is metadata for import/addressing (M3), not a separate
    // namespace. The flat list drives KB building; the original nested
    // structure is used afterward to scope vocabulary enforcement per `use`.
    let mut flat: Vec<&Statement> = Vec::new();
    flatten_clauses(&program.statements, &mut flat)?;

    // ADJ-FORMULA-LIBRARIES rung-0: register every `formula` from every
    // `formulabook` into a name→definition map, up front (formulas are
    // order-independent declarations). Each is validated as it is registered:
    // parameter-scoping (no free identifier in the body) and the
    // provenance-required lint (a shipped formula must be sourced). A later
    // `? name(args)` looks the name up here and APPLIES it — a named, importable,
    // reusable `let` (see the `Statement::Query` arm below).
    let mut formulas: HashMap<&str, &FormulaDef> = HashMap::new();
    for stmt in flat.iter().copied() {
        if let Statement::Formulabook { formulas: defs, .. } = stmt {
            for fd in defs {
                validate_formula(fd)?;
                if formulas.insert(fd.name.as_str(), fd).is_some() {
                    return Err(LowerError::DuplicateFormula {
                        formula: fd.name.clone(),
                    });
                }
            }
        }
    }

    // ADJ-FORMULA-LIBRARIES FL-10 (§3D) rung-0 of the CAS-wiring rung: register
    // every `symbolic … for <var>` the same way — order-independent, validated as
    // it is registered. Unlike a `formula`, a `symbolic` clause is never itself
    // COMPOSED into (its equation is solved, not substituted), so its map is
    // consulted only from the `Statement::Query` arm below, never from
    // `lower_expr`/`expand_applies_traced`.
    let mut symbolics: HashMap<&str, &SymbolicDef> = HashMap::new();
    for stmt in flat.iter().copied() {
        if let Statement::Formulabook {
            symbolics: defs, ..
        } = stmt
        {
            for sd in defs {
                validate_symbolic(sd)?;
                if symbolics.insert(sd.name.as_str(), sd).is_some() {
                    return Err(LowerError::DuplicateSymbolic {
                        symbolic: sd.name.clone(),
                    });
                }
            }
        }
    }

    // ADJ-TABLES RS-5c: register every `table`'s columns + rows into a name→table
    // map, up front (like the formula map — tables are order-independent, and a
    // `? lookup` may precede the table it reads, or read an imported one). A range
    // lookup validates its table/columns against this map and needs the rows to
    // check the key column is numeric.
    #[allow(clippy::type_complexity)]
    let mut tables: HashMap<&str, (&[String], &[crate::ast::TableRow])> = HashMap::new();
    for stmt in flat.iter().copied() {
        if let Statement::Table {
            name,
            columns,
            rows,
            ..
        } = stmt
        {
            // Last-declaration-wins would leave the earlier block's rows in the
            // KB but outside the goal shape a lookup builds from the winner, so
            // they would be silently unreachable rather than merged.
            if tables
                .insert(name.as_str(), (columns.as_slice(), rows.as_slice()))
                .is_some()
            {
                return Err(LowerError::DuplicateTable {
                    table: name.clone(),
                });
            }
        }
    }
    // ADJ-TABLES RS-5c: the validated range/bracket lookups, run by the CLI tactic.
    let mut range_lookups: Vec<LoweredRangeLookup> = Vec::new();

    for stmt in flat.iter().copied() {
        match stmt {
            Statement::Prior {
                probability,
                conclusion,
                annotations,
            } => {
                // Guard the engine's `from_probability` assertion: a
                // probability outside (0, 1) would panic. Reject it as a
                // clean lowering error instead.
                if !(probability.is_finite() && *probability > 0.0 && *probability < 1.0) {
                    return Err(LowerError::InvalidProbability {
                        value: *probability,
                    });
                }
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                let clause = PriorClause::from_probability(lower_term(conclusion), *probability)
                    .with_provenance(prov);
                kb.add_prior(clause).map_err(|e| match e {
                    KbError::ConflictingPriors { conclusion, .. } => LowerError::DuplicatePrior {
                        conclusion_name: format!("{conclusion:?}"),
                    },
                })?;
            }
            Statement::Contributes {
                lr,
                evidence,
                conclusion,
                annotations,
            } => {
                check_lr(*lr)?;
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                match evidence {
                    // Ordinary term evidence → single-source LR contribution.
                    Evidence::Term(t) => {
                        let clause =
                            ContributionClause::from_lr(lower_term(conclusion), lower_term(t), *lr)
                                .with_provenance(prov);
                        kb.add_contribution(clause);
                    }
                    // Numeric predicate evidence → predicate-gated contribution.
                    // The comparison is evaluated on the CPU at decision time;
                    // a saturating `lr` makes the rule deterministic.
                    Evidence::Predicate { lhs, op, rhs } => match lhs {
                        // The ordinary case: the LHS is a bare slot identifier — an
                        // observed value or a `let`-derived one. Gate on it directly;
                        // the comparison runs on the CPU at decision time (a
                        // saturating `lr` makes the rule deterministic). This slot is
                        // read at DECISION time, so it needn't exist yet.
                        ExprAst::Ref(slot) => {
                            let clause = PredicateContributionClause::from_lr_expr(
                                lower_term(conclusion),
                                slot.clone(),
                                lower_cmp_op(*op),
                                lower_expr(rhs, &formulas)?,
                                *lr,
                            )
                            .with_provenance(prov);
                            kb.add_predicate_contribution(clause);
                        }
                        // RS-1 BRANCH ON A FORMULA: the LHS is a formula application
                        // (`bmi(body_mass, height) >= 30`). The formula reads observed
                        // slots (`body_mass`/`height`) that a *consumer* supplies —
                        // and, because a library declares the branch while the consumer
                        // `observe`s the numbers, those observations arrive AFTER this
                        // clause in lowering order. So we DEFER: record the branch now
                        // and compute the formula once the KB is fully populated (see
                        // the deferred-predicate pass after the statement loop). The
                        // formula becomes a derived slot; the predicate then gates on
                        // it exactly like any other derived value.
                        _ => {
                            deferred_formula_predicates.push(DeferredFormulaPredicate {
                                lhs: lhs.clone(),
                                op: *op,
                                rhs: rhs.clone(),
                                lr: *lr,
                                conclusion: lower_term(conclusion),
                                prov,
                            });
                        }
                    },
                }
            }
            Statement::Interacts {
                lr,
                evidence_set,
                conclusion,
                annotations,
            } => {
                check_lr(*lr)?;
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                let clause = JointContributionClause::from_lr(
                    lower_term(conclusion),
                    evidence_set.iter().map(lower_term).collect(),
                    *lr,
                )
                .with_provenance(prov);
                kb.add_joint_contribution(clause);
            }
            Statement::Observe { term, annotations } => {
                check_ground_fact(term)?;
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                if let AstTerm::Compound { functor, .. } = term {
                    unavailable_bindings.remove(functor);
                }
                kb.add_fact(Fact::certain(lower_term(term)).with_provenance(prov));
            }
            Statement::Relate { edge, annotations } => {
                // A ground relational edge → a Certain Fact carrying its citation
                // as provenance, so a binding query's answer can name the edge
                // (and its source) as its proof. The edge term's functor is the
                // relation; its arguments are the entities.
                check_ground_fact(edge)?;
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                kb.add_fact(Fact::certain(lower_term(edge)).with_provenance(prov));
            }
            Statement::Functional { functor, arity } => {
                // ADJ73 PR-C: declare the predicate functional on its last argument, so
                // conflicting derivations are resolved by precedence (enumerate_governing).
                kb.declare_functional(functor, *arity);
            }
            Statement::ContextOrder { edges } => {
                // ADJ73 PR-B: each `a > b` edge asserts that context `a` outranks context `b`
                // (lex superior) — consulted before the priority tier in resolution.
                for (higher, lower) in edges {
                    kb.add_context_outranks(higher.clone(), lower.clone());
                }
            }
            Statement::Rule {
                head,
                body,
                annotations,
                priority,
                context,
            } => {
                // A derivation rule → `logic_engine::Rule { head, body }`. Head and body
                // share ONE variable scope so a `$Var` in the head unifies with the same
                // `$Var` in a body literal (clause-scope, like a binding query). `not <lit>`
                // lowers to negation-as-failure. The citation (if grounded) rides on the
                // rule as provenance — a CAS rule stays byte-traceable.
                let mut vars = HashMap::new();
                let head_term = lower_term_scoped(head, &mut vars);
                let body_lits: Vec<BodyLiteral> = body
                    .iter()
                    .map(|lit| {
                        let t = lower_term_scoped(&lit.term, &mut vars);
                        if lit.negated {
                            BodyLiteral::Neg(t)
                        } else {
                            BodyLiteral::Pos(t)
                        }
                    })
                    .collect();
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                // ADJ73 PR-C: map the optional named tier → Priority (absent ⇒ Default).
                let tier = match priority.as_deref() {
                    None | Some("default") => Priority::Default,
                    Some("specific") => Priority::Specific,
                    Some("authoritative") => Priority::Authoritative,
                    Some("mandatory") => Priority::Mandatory,
                    Some(other) => {
                        return Err(LowerError::UnknownPriorityTier { tier: other.into() })
                    }
                };
                // ADJ73 PR-B: the optional `context: <name>` grounds the rule in a context.
                let mut rule = Rule::certain(head_term, body_lits)
                    .with_provenance(prov)
                    .with_priority(tier);
                if let Some(ctx) = context {
                    rule = rule.with_context(ctx.clone());
                }
                rule_shapes.push((rule.head.clone(), rule.body.clone()));
                kb.add_rule(rule);
            }
            Statement::Query { conclusion } => {
                // ADJ-FORMULA-LIBRARIES rung-0: is this a FORMULA APPLICATION? If the
                // goal's functor names a declared `formula` with matching arity
                // (`? bmi(body_mass, height)`), APPLY it: bind each parameter to its
                // argument, substitute into the formula body, and evaluate through the
                // SAME `ComputeExpr` evaluator a `let` uses — a formula is a named,
                // importable, reusable `let`. The result is bound as a derived value
                // named after the formula, carrying the formula's cited provenance so
                // the computed answer is auditable back to WHY its formula is trusted.
                if let Some(fd) = formula_for_query(conclusion, &formulas)? {
                    let primary = annotations_to_provenance(&fd.annotations, &annotation_budget)?;
                    let mut applications = vec![FormulaApplicationTrace {
                        formula: fd.name.clone(),
                        provenance: primary.clone(),
                    }];
                    let mut guards = Vec::new();
                    if let Some(mut abstention) =
                        unavailable_query_argument(conclusion, &unavailable_bindings)
                    {
                        abstention.name = fd.name.clone();
                        formula_executions.push(FormulaExecutionTrace {
                            export: fd.name.clone(),
                            formula_sequence: abstention.formula_sequence.clone(),
                            guards: abstention.guards.clone(),
                            body: FormulaBodyTrace::WithheldPreconditionFailed,
                        });
                        annotation_budget.charge_abstention(&abstention)?;
                        formula_abstentions.push(abstention);
                        continue;
                    }
                    let substituted = match apply_formula(
                        fd,
                        conclusion,
                        &kb,
                        &applications,
                        &mut guards,
                        &formulas,
                        &annotation_budget,
                    ) {
                        Ok(value) => value,
                        Err(LowerError::FormulaPreconditionAbstained { abstention }) => {
                            let mut abstention = *abstention;
                            abstention.name = fd.name.clone();
                            formula_executions.push(FormulaExecutionTrace {
                                export: fd.name.clone(),
                                formula_sequence: abstention.formula_sequence.clone(),
                                guards: abstention.guards.clone(),
                                body: FormulaBodyTrace::WithheldPreconditionFailed,
                            });
                            unavailable_bindings.insert(fd.name.clone(), abstention.clone());
                            annotation_budget.charge_abstention(&abstention)?;
                            formula_abstentions.push(abstention);
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    // RS-1 composition: the substituted body may ITSELF apply other
                    // formulas (`ratio(n, d) = quotient(n, d)`). Expand every nested
                    // application recursively — with the depth guard — collecting the
                    // provenance chain of each applied formula, then lower the
                    // fully-expanded (application-free) expression through the SAME
                    // `compute` path a `let` uses.
                    let (expanded, chain) = match expand_applies_traced(
                        &substituted,
                        &formulas,
                        &kb,
                        0,
                        &mut applications,
                        &mut guards,
                        &annotation_budget,
                    ) {
                        Ok(value) => value,
                        Err(LowerError::FormulaPreconditionAbstained { abstention }) => {
                            let mut abstention = *abstention;
                            abstention.name = fd.name.clone();
                            formula_executions.push(FormulaExecutionTrace {
                                export: fd.name.clone(),
                                formula_sequence: abstention.formula_sequence.clone(),
                                guards: abstention.guards.clone(),
                                body: FormulaBodyTrace::WithheldPreconditionFailed,
                            });
                            unavailable_bindings.insert(fd.name.clone(), abstention.clone());
                            annotation_budget.charge_abstention(&abstention)?;
                            formula_abstentions.push(abstention);
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    let cexpr = lower_expr(&expanded, &formulas)?;
                    let derived = compute(fd.name.clone(), &cexpr, &kb).map_err(|e| {
                        LowerError::ComputationFailed {
                            name: fd.name.clone(),
                            detail: format!("{e:?}"),
                        }
                    })?;
                    // The provenance-required lint already guaranteed a non-empty
                    // source at registration; stamp the resolved envelope onto the
                    // value — and COMPOSE the nested chain, so a value computed via
                    // `quotient` carries BOTH `ratio`'s cite (primary) and
                    // `quotient`'s (a corroboration). The derivation is auditable
                    // back to every formula that produced it.
                    let prov = compose_provenance(primary.clone(), &chain);
                    let mut formula_sources = vec![primary];
                    formula_sources.extend(chain.iter().cloned());
                    unavailable_bindings.remove(&fd.name);
                    kb.add_derived(
                        derived
                            .with_formula_sources(prov, formula_sources)
                            .as_query_answer(),
                    );
                    formula_executions.push(FormulaExecutionTrace {
                        export: fd.name.clone(),
                        formula_sequence: applications,
                        guards,
                        body: FormulaBodyTrace::Evaluated,
                    });
                } else if let Some(sd) = symbolic_for_query(conclusion, &symbolics)? {
                    // ADJ-FORMULA-LIBRARIES FL-10 (§3D) rung-0: a `symbolic … for
                    // <var>` APPLICATION. Deliberately a separate, simpler path from
                    // the `formula` arm above — no preconditions, no nested-application
                    // expansion, no abstention machinery (rung-0 requires every
                    // non-target parameter bound to a plain slot/number at the call
                    // site, so there is nothing to abstain FROM). Bind the parameters,
                    // solve the single linear equation for the target, and bind the
                    // result the same way a plain `formula` application does — through
                    // the SAME `compute` path, carrying the SAME provenance envelope.
                    let solved = apply_symbolic(sd, conclusion, &kb, &formulas)?;
                    let cexpr = lower_expr(&solved, &formulas)?;
                    let derived = compute(sd.name.clone(), &cexpr, &kb).map_err(|e| {
                        LowerError::ComputationFailed {
                            name: sd.name.clone(),
                            detail: format!("{e:?}"),
                        }
                    })?;
                    let prov = annotations_to_provenance(&sd.annotations, &annotation_budget)?;
                    kb.add_derived(derived.with_provenance(prov).as_query_answer());
                } else {
                    // An ordinary query. Lower with a per-query variable scope so
                    // repeated `$Var`s in one goal share identity (Prolog clause-scope
                    // semantics). A ground hypothesis query lowers as before.
                    let mut vars = HashMap::new();
                    queries.push(lower_term_scoped(conclusion, &mut vars));
                    query_sources.push(conclusion);
                }
            }
            Statement::RangeLookup {
                table,
                key_col,
                key_value,
                mode,
                value_col,
            } => {
                // ADJ-TABLES RS-5c: validate a `? lookup … mode range …` against the
                // table registry and resolve the key/value columns to positional
                // indices, so the runtime tactic never has to re-parse column names.
                let (columns, rows) =
                    tables
                        .get(table.as_str())
                        .ok_or_else(|| LowerError::LookupUnknownTable {
                            table: table.clone(),
                        })?;
                // Mode: `range` reads the table as a step function (bracket
                // lookup); `interpolated` reads it as a piecewise-linear function
                // between breakpoints (RS-5d); `nearest` snaps the query to the
                // closest key (nearest-neighbour, RS-5f). All three are built; any
                // other word is not a tactic at all.
                match mode.as_str() {
                    "range" | "interpolated" | "nearest" => {}
                    _ => return Err(LowerError::LookupUnknownMode { mode: mode.clone() }),
                }
                let key_index = columns.iter().position(|c| c == key_col).ok_or_else(|| {
                    LowerError::LookupUnknownColumn {
                        table: table.clone(),
                        column: key_col.clone(),
                    }
                })?;
                let value_index = columns.iter().position(|c| c == value_col).ok_or_else(|| {
                    LowerError::LookupUnknownColumn {
                        table: table.clone(),
                        column: value_col.clone(),
                    }
                })?;
                // The key column must be numeric in EVERY row — a `range` lookup
                // compares the query against it on the exact numeric path, so an
                // atom/string key cell is a compile error (never a silent skip).
                for (i, row) in rows.iter().enumerate() {
                    if !matches!(
                        row.cells.get(key_index),
                        Some(crate::ast::TableCell::Number(_))
                    ) {
                        return Err(LowerError::LookupNonNumericKeyColumn {
                            table: table.clone(),
                            column: key_col.clone(),
                            row: i,
                        });
                    }
                }
                // Two rows may not share a breakpoint. `range` selects the
                // GREATEST key `<= q`, and with the key tied that "greatest" is
                // whichever row the proof enumeration reached first — so one row
                // answered and the other vanished, silently, carrying its own
                // citation with it. In a system whose answers ARE their
                // citations, quietly discarding an equally-applicable row is the
                // worst shape a wrong answer can take: it looks fully sourced.
                //
                // `nearest` already breaks ties deterministically (to the smaller
                // key) and says so. That is right for nearest, where two rows can
                // legitimately sit either side of a query. A duplicate BREAKPOINT
                // is different: it is not a tie to resolve, it is a table that
                // defines two different answers for one interval. Reject it here,
                // where the row indices are still available to name, rather than
                // picking one at query time.
                //
                // Compared as exact rationals, so `10` and `10.0` are the same
                // breakpoint — an `f64` compare would be the lossy shortcut this
                // path exists to avoid.
                let key_rational = |cell: Option<&crate::ast::TableCell>| match cell {
                    Some(crate::ast::TableCell::Number(NumLit::Int(value))) => {
                        Some(ExactRational::from_i128(*value as i128))
                    }
                    Some(crate::ast::TableCell::Number(NumLit::Exact(value))) => {
                        Some(ExactRational::from_ratio(value.to_rational()))
                    }
                    _ => None,
                };
                // Sort-then-scan, not a nested search: each key is converted to a
                // rational ONCE and compared O(n log n) times. The obvious nested
                // version is O(n²) AND re-runs a `BigDecimal::to_rational()`
                // allocation per comparison, which on a 4000-row calibration
                // table — an ordinary size for the growth-chart and tax-table
                // cases this feature exists for — turned a 1s compile into 8s,
                // once per lookup statement over that table.
                let mut keyed: Vec<(usize, ExactRational)> = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(index, row)| {
                        key_rational(row.cells.get(key_index)).map(|key| (index, key))
                    })
                    .collect();
                keyed.sort_by(|left, right| left.1.as_ratio().cmp(right.1.as_ratio()));
                if let Some(pair) = keyed
                    .windows(2)
                    .find(|pair| pair[0].1.as_ratio() == pair[1].1.as_ratio())
                {
                    // Report in source order, so the message points at the rows
                    // the way the file reads.
                    let (earlier, later) = (pair[0].0.min(pair[1].0), pair[0].0.max(pair[1].0));
                    return Err(LowerError::LookupDuplicateKey {
                        table: table.clone(),
                        column: key_col.clone(),
                        rows: (earlier, later),
                    });
                }
                // `interpolated` additionally computes on the VALUE column, so it
                // too must be numeric in every row (RS-5d). `range` returns the value
                // cell verbatim (it may be a category label), so it skips this check.
                if mode == "interpolated" {
                    for (i, row) in rows.iter().enumerate() {
                        if !matches!(
                            row.cells.get(value_index),
                            Some(crate::ast::TableCell::Number(_))
                        ) {
                            return Err(LowerError::LookupNonNumericValueColumn {
                                table: table.clone(),
                                column: value_col.clone(),
                                row: i,
                            });
                        }
                    }
                }
                range_lookups.push(LoweredRangeLookup {
                    table: table.clone(),
                    arity: columns.len(),
                    key_index,
                    value_index,
                    key_col: key_col.clone(),
                    value_col: value_col.clone(),
                    key_value: lower_numlit(key_value),
                    mode: mode.clone(),
                });
            }
            Statement::Let { name, expr } => {
                let binding_origin = match binding_origins {
                    Some(origins) => {
                        let origin = origins.get(binding_cursor).ok_or_else(|| {
                            LowerError::BindingOriginMismatch {
                                detail: format!("missing parser origin for let {name}"),
                            }
                        })?;
                        if origin.binding.name != *name || origin.binding.expression != *expr {
                            return Err(LowerError::BindingOriginMismatch {
                                detail: format!(
                                    "parser origin disagrees with lowered let {name}"
                                ),
                            });
                        }
                        Some(origin.clone())
                    }
                    None => None,
                };
                binding_cursor += 1;
                // Evaluate the formula against the facts (and any earlier
                // `let`s) seen so far — statements lower in source order, so a
                // `let` sees every `observe` above it. The engine builds the
                // derivation tree; the model never computed anything.
                //
                // RS-1: a `let` may itself APPLY a library formula
                // (`let r = ratio(a, b)`); expand every nested application first,
                // collecting the applied-formula provenance chain.
                if let Some(mut abstention) = unavailable_expression(expr, &unavailable_bindings) {
                    abstention.name = name.clone();
                    unavailable_bindings.insert(name.clone(), abstention.clone());
                    annotation_budget.charge_abstention(&abstention)?;
                    formula_abstentions.push(abstention);
                    continue;
                }
                let (expanded, chain) =
                    match expand_applies(expr, &formulas, &kb, 0, &annotation_budget) {
                        Ok(value) => value,
                        Err(LowerError::FormulaPreconditionAbstained { abstention }) => {
                            let mut abstention = *abstention;
                            abstention.name = name.clone();
                            unavailable_bindings.insert(name.clone(), abstention.clone());
                            annotation_budget.charge_abstention(&abstention)?;
                            formula_abstentions.push(abstention);
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                let cexpr = lower_expr(&expanded, &formulas)?;
                let derived = compute(name.clone(), &cexpr, &kb).map_err(|e| {
                    LowerError::ComputationFailed {
                        name: name.clone(),
                        detail: format!("{e:?}"),
                    }
                })?;
                // A plain `let` over observed slots has an empty chain and no
                // library provenance (its audit trail is the derivation tree). A
                // `let` that applied formulas carries their composed cites.
                let derived = match compose_chain(&chain) {
                    Some(prov) => derived.with_formula_sources(prov, chain.clone()),
                    None => derived,
                };
                unavailable_bindings.remove(name);
                let computation_id = kb.derived_bindings().len();
                let source_dimension = derived.dim.tag();
                kb.add_derived(derived);
                if let Some(origin) = binding_origin {
                    computation_bindings.insert(
                        computation_id,
                        ComputationBinding {
                            origin,
                            source_plan: cexpr,
                            source_dimension,
                        },
                    );
                }
            }
            Statement::Uncertain {
                domain,
                conclusion,
                annotations,
            } => {
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                let marker = UncertaintyMarker::new(
                    lower_term(conclusion),
                    domain.iter().map(lower_term).collect(),
                )
                .with_provenance(prov);
                kb.add_uncertainty_marker(marker);
            }
            // ---- constraint sublanguage (track B) ----
            Statement::Symbol { name, sort } => {
                constraints.symbols.push((name.clone(), lower_term(sort)));
            }
            Statement::Constrain { lhs, op, rhs } => {
                // Keep both sides unevaluated — they mention symbols the solver
                // will assign. lower_expr is a pure ExprAst → ComputeExpr map.
                constraints.constraints.push(LoweredConstraint {
                    lhs: lower_expr(lhs, &formulas)?,
                    op: *op,
                    rhs: lower_expr(rhs, &formulas)?,
                });
            }
            Statement::SolveFor { names } => {
                constraints.solve_for.extend(names.iter().cloned());
            }
            Statement::Check => {
                constraints.check = true;
            }
            Statement::Optimize { dir, objective } => {
                // Keep the objective unevaluated — it mentions the symbols the
                // LP solver assigns. A second `minimize`/`maximize` overwrites
                // the first (a program declares one objective).
                constraints.objective = Some((*dir, lower_expr(objective, &formulas)?));
            }
            // ---- dictionary (MYCIN-2026) ----
            Statement::Define(def) => dictionary.push(def.clone()),
            Statement::Dictionary { defines, .. } => dictionary.extend(defines.iter().cloned()),
            // ---- rulebook + use (MYCIN-2026 M2) ----
            // `use` is purely a vocabulary binding (handled in enforcement
            // below); it adds nothing to the KB. `Rulebook` never reaches here
            // — `flatten_clauses` expanded it into its inner clauses already.
            Statement::Use(_) => {}
            Statement::Rulebook { .. } => {}
            // A `formulabook` adds nothing to the KB itself — its formulas were
            // registered (and validated) in the pre-pass above, ready to be
            // APPLIED by a matching `? name(args)`. The inner `use <dict>`
            // bindings are documentation of the vocabulary the formulas are typed
            // against (rung-0 does not enforce dictionary typing of parameters).
            Statement::Formulabook { .. } => {}
            // ---- table (ADJ-TABLES RS-5) ----
            // Each row lowers to a ground relation `name(cell1, …, celln)`
            // carrying the table's provenance — byte-identical to how a `relate`
            // edge lowers (above) — so EXACT lookup is just the existing SLD
            // binding query, and a looked-up NUMBER feeds a `let`/`formula` via
            // the existing arity-1 slot/`Ref` path. Two guards keep a table honest:
            // (1) the arity of every row must match the declared `columns` (a wrong
            // arity would silently never match, or shadow, a real lookup); and
            // (2) the provenance-required lint — a shipped table must be sourced,
            // exactly like `formula`/`relate` (the whole reason a table is
            // first-class is to be the auditable home for a *cited* published table).
            Statement::Table {
                name,
                uses: _,
                columns,
                rows,
                annotations,
            } => {
                if columns.is_empty() {
                    return Err(LowerError::TableNoColumns {
                        table: name.clone(),
                    });
                }
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                if prov.source.trim().is_empty() {
                    return Err(LowerError::TableMissingProvenance {
                        table: name.clone(),
                    });
                }
                for (i, row) in rows.iter().enumerate() {
                    if row.cells.len() != columns.len() {
                        return Err(LowerError::TableArity {
                            table: name.clone(),
                            expected: columns.len(),
                            row: i,
                            got: row.cells.len(),
                        });
                    }
                    let args: Vec<CoreTerm> = row.cells.iter().map(lower_cell).collect();
                    // ADJ-TABLES RS-5e: each row already becomes its OWN `Fact`, and
                    // every citation path (exact recall, range lookup, the proof
                    // DAG's `via_facts`) cites *the fact that produced the answer* —
                    // so stamping the ROW's provenance here is the whole fix, with no
                    // renderer change. A row that wrote its own `{ … }` block
                    // overrides the envelope field-by-field; a row without one gets
                    // the envelope unchanged (pre-RS-5e behaviour).
                    let row_prov = row_provenance(&prov, &row.annotations, &annotation_budget)?;
                    kb.add_fact(Fact::certain(compound(name, args)).with_provenance(row_prov));
                }
            }
            // ---- statemachine (ADJ-STATEMACHINE RS-3b) ----
            // Lower the STRUCTURE to a provenanced record the driver (RS-3c) will
            // read. No driver, no execution here. Five static well-formedness
            // checks — the typed `Sm*` errors — keep a machine honest before it can
            // enter a library:
            //   (1) SmMissingProvenance — a shipped machine must be sourced (the
            //       same write gate `formula`/`relate`/`table` enforce).
            //   (2) SmBudgetNotPositive — the step budget is the termination
            //       guarantee, so it must be ≥ 1.
            //   (3) SmMissingInitial — a non-empty entry-state name is present.
            //   (4) SmUnknownState — the initial name and every transition target
            //       resolve to a declared `state`.
            //   (5) SmMissingExit — at least one `exit when … yield …`, so a run
            //       can halt on a criterion, not only on the budget.
            // Guards and actions lower to the SAME term/compute forms the rest of
            // the language uses (no parallel evaluator).
            Statement::StateMachine {
                name,
                uses: _,
                initial,
                states,
                exits,
                budget,
                annotations,
            } => {
                let prov = annotations_to_provenance(annotations, &annotation_budget)?;
                if prov.source.trim().is_empty() {
                    return Err(LowerError::SmMissingProvenance {
                        machine: name.clone(),
                    });
                }
                if *budget < 1 {
                    return Err(LowerError::SmBudgetNotPositive {
                        machine: name.clone(),
                    });
                }
                if initial.trim().is_empty() {
                    return Err(LowerError::SmMissingInitial {
                        machine: name.clone(),
                    });
                }
                // The declared state names — the universe every control-flow target
                // (the initial state + every transition target) must resolve into.
                let declared: std::collections::HashSet<&str> =
                    states.iter().map(|s| s.name.as_str()).collect();
                if !declared.contains(initial.as_str()) {
                    return Err(LowerError::SmUnknownState {
                        machine: name.clone(),
                        state: initial.clone(),
                    });
                }
                if exits.is_empty() {
                    return Err(LowerError::SmMissingExit {
                        machine: name.clone(),
                    });
                }
                let mut lowered_states = Vec::with_capacity(states.len());
                for st in states {
                    let mut lowered_trs = Vec::with_capacity(st.transitions.len());
                    for tr in &st.transitions {
                        if !declared.contains(tr.target.as_str()) {
                            return Err(LowerError::SmUnknownState {
                                machine: name.clone(),
                                state: tr.target.clone(),
                            });
                        }
                        let actions = tr
                            .actions
                            .iter()
                            .map(|a| match a {
                                SmAction::Assert(t) => check_ground_fact(t)
                                    .map(|()| LoweredAction::Assert(lower_term(t))),
                            })
                            .collect::<Result<Vec<_>, LowerError>>()?;
                        lowered_trs.push(LoweredTransition {
                            guard: lower_sm_guard(&tr.guard, &formulas)?,
                            target: tr.target.clone(),
                            actions,
                        });
                    }
                    lowered_states.push(LoweredState {
                        name: st.name.clone(),
                        transitions: lowered_trs,
                    });
                }
                let lowered_exits = exits
                    .iter()
                    .map(|ex| {
                        Ok::<_, LowerError>(LoweredExit {
                            guard: lower_sm_guard(&ex.guard, &formulas)?,
                            yield_expr: lower_expr(&ex.yield_expr, &formulas)?,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                state_machines.push(LoweredStateMachine {
                    name: name.clone(),
                    initial: initial.clone(),
                    states: lowered_states,
                    exits: lowered_exits,
                    budget: *budget,
                    provenance: prov,
                });
            }
            // ---- argument graph (ADJ-ARGUMENT-IR ADR-2) ----
            // The argument DESUGARS AWAY into the existing substrate (§2.3): each
            // premise → a provenanced ground `Fact`; each inference → a `Rule` whose
            // body is the terms it cites `from`. After this arm there is no argument
            // object left in the KB — the engine derives the thesis from the facts +
            // rules, `--explain` renders that proof DAG as the argument, and `adj-verify`
            // re-checks it, all via the machinery `relate`/`rule` already feed. We
            // validate two things the surface cannot: unique
            // element names, and that every `from` reference resolves to a prior name.
            Statement::Argument {
                name,
                premises,
                inferences,
            } => {
                // name → the AST term this element binds (a premise's claim or an
                // inference's conclusion), so a later `from` resolves to its term.
                let mut bound: HashMap<&str, &AstTerm> = HashMap::new();
                for p in premises {
                    if bound.contains_key(p.name.as_str()) {
                        return Err(LowerError::ArgDuplicateName {
                            argument: name.clone(),
                            name: p.name.clone(),
                        });
                    }
                    // The `: <kind>` slot accepts any identifier and is carried
                    // as the annotation `kind`, so writing `@kind` as well is a
                    // duplicate. Like every annotation, nothing reads it.
                    let mut authored = vec![Annotation::Meta {
                        key: "kind".to_string(),
                        value: p.kind.clone(),
                    }];
                    authored.extend(p.annotations.iter().cloned());
                    let prov = annotations_to_provenance(&authored, &annotation_budget)?;
                    // Structural grounding gate (ADJ-ARGUMENT-IR §3, ADR-3): a shipped
                    // argument must be *sourced* — every premise cites the bytes it is
                    // read from, the same "must be sourced" lint `table`/`statemachine`/
                    // `formula` enforce. The deterministic byte-ANCHOR (is that cite a
                    // verbatim slice of the pinned source?) is delivered by the ADR-4
                    // `adj-verify` argument pass, which reuses `verify_quote`; this lint is
                    // its precondition — an un-cited premise cannot even be anchored.
                    if prov.source.trim().is_empty() {
                        return Err(LowerError::ArgMissingProvenance {
                            argument: name.clone(),
                            element: p.name.clone(),
                        });
                    }
                    check_ground_fact(&p.claim)?;
                    kb.add_fact(Fact::certain(lower_term(&p.claim)).with_provenance(prov));
                    bound.insert(p.name.as_str(), &p.claim);
                }
                for inf in inferences {
                    if bound.contains_key(inf.name.as_str()) {
                        return Err(LowerError::ArgDuplicateName {
                            argument: name.clone(),
                            name: inf.name.clone(),
                        });
                    }
                    // Head and the (resolved) body share ONE variable scope, exactly
                    // like a `rule { head when: … }`, so a `$Var` in the conclusion
                    // unifies with the same `$Var` in a referenced premise term.
                    let mut vars = HashMap::new();
                    let head_term = lower_term_scoped(&inf.conclusion, &mut vars);
                    let mut body_lits: Vec<BodyLiteral> = Vec::with_capacity(inf.from.len());
                    for r in &inf.from {
                        let ref_term: &AstTerm =
                            bound.get(r.as_str()).copied().ok_or_else(|| {
                                LowerError::ArgUnknownReference {
                                    argument: name.clone(),
                                    reference: r.clone(),
                                }
                            })?;
                        body_lits.push(BodyLiteral::Pos(lower_term_scoped(ref_term, &mut vars)));
                    }
                    // AR-3 UNDERCUT — each `unless <defeater>` lowers to a NAF (`not`)
                    // body literal, in the SAME variable scope as head+body, so the step
                    // fires only WHILE its warrant is not defeated. Unlike a `from` ref,
                    // a defeater is a raw proposition (derived by another step/fact), so it
                    // does NOT resolve against `bound` — it is lowered as written.
                    for u in &inf.unless {
                        body_lits.push(BodyLiteral::Neg(lower_term_scoped(u, &mut vars)));
                    }
                    let prov = annotations_to_provenance(&inf.annotations, &annotation_budget)?;
                    // Same structural grounding gate for the inference's WARRANT (§3): an
                    // inference step must cite why its antecedents entail its conclusion —
                    // an un-warranted step is exactly the un-grounded reasoning move this
                    // gate exists to reject.
                    if prov.source.trim().is_empty() {
                        return Err(LowerError::ArgMissingProvenance {
                            argument: name.clone(),
                            element: inf.name.clone(),
                        });
                    }
                    // AR-3 REBUT — tag the inference's grounding CONTEXT, exactly as
                    // `rule { … context: … }` does (ADJ73 PR-B). With a `functional` thesis
                    // and a `context_order`, a rival inference in an outranking context
                    // defeats this one — the engine withdraws the loser.
                    let mut rule = Rule::certain(head_term, body_lits).with_provenance(prov);
                    if let Some(ctx) = &inf.context {
                        rule = rule.with_context(ctx.clone());
                    }
                    rule_shapes.push((rule.head.clone(), rule.body.clone()));
                    kb.add_rule(rule);
                    bound.insert(inf.name.as_str(), &inf.conclusion);
                }
            }
            // ---- import (MYCIN-2026 M3) ----
            // Imports are resolved away by `crate::resolve` before lowering; one
            // reaching here means `compile` was called on an unresolved program.
            Statement::Import(path) => {
                return Err(LowerError::UnresolvedImport { path: path.clone() })
            }
        }
    }

    // ADJ-RULE-SUBSTRATE RS-1 — deferred branch-on-formula pass. Every statement
    // (and therefore every `observe`d input) is now in the KB, so we can compute
    // each formula-application predicate LHS into a derived value and gate the
    // contribution on it. This is what lets a *library* declare `contributes … from
    // bmi(body_mass, height) >= 30 to obese` and a separate *consumer* supply the
    // numbers: the branch and the observations meet here, in the completed KB.
    for d in &deferred_formula_predicates {
        // Expand the application (recursively; formula-calls-formula supported),
        // collecting its provenance chain, then compute it against the full KB.
        let (expanded, chain) = match expand_applies(&d.lhs, &formulas, &kb, 0, &annotation_budget)
        {
            Ok(value) => value,
            Err(LowerError::FormulaPreconditionAbstained { abstention }) => {
                let mut abstention = *abstention;
                abstention.name = match &d.lhs {
                    ExprAst::Apply(name, _) => name.clone(),
                    _ => "__branch_lhs".to_string(),
                };
                unavailable_bindings.insert(abstention.name.clone(), abstention.clone());
                annotation_budget.charge_abstention(&abstention)?;
                formula_abstentions.push(abstention);
                continue;
            }
            Err(error) => return Err(error),
        };
        let slot_name = match &d.lhs {
            ExprAst::Apply(name, _) => name.clone(),
            // A compound LHS expression that merely *contains* an application gets a
            // stable synthesized slot name (direct applications are the common case).
            _ => "__branch_lhs".to_string(),
        };
        let cexpr = lower_expr(&expanded, &formulas)?;
        let derived =
            compute(slot_name.clone(), &cexpr, &kb).map_err(|e| LowerError::ComputationFailed {
                name: slot_name.clone(),
                detail: format!("{e:?}"),
            })?;
        // The derived slot carries the applied formula's composed provenance — so
        // the audit trail for a fired `obese` verdict cites BOTH the WHO obesity
        // threshold (on the contribution clause) AND the BMI definition (here).
        let derived = match compose_chain(&chain) {
            Some(prov) => derived.with_formula_sources(prov, chain.clone()),
            None => derived,
        };
        // Most RHS expressions do not refer to the staged LHS and expand against
        // the original KB. A self-dependent RHS uses the engine's one-binding
        // transactional overlay, which removes the candidate and its plan before
        // returning instead of cloning the complete KB.
        let mut rhs_refs = Vec::new();
        collect_refs(&d.rhs, &mut rhs_refs);
        let (derived, rhs_result) = if rhs_refs.iter().any(|name| name == &slot_name) {
            kb.with_staged_derived(derived, |view| {
                expand_applies(&d.rhs, &formulas, view, 0, &annotation_budget)
            })
        } else {
            (
                derived,
                expand_applies(&d.rhs, &formulas, &kb, 0, &annotation_budget),
            )
        };
        let (rhs_expanded, rhs_chain) = match rhs_result {
            Ok(value) => value,
            Err(LowerError::FormulaPreconditionAbstained { abstention }) => {
                let mut abstention = *abstention;
                abstention.name = match &d.rhs {
                    ExprAst::Apply(name, _) => name.clone(),
                    _ => "__branch_rhs".to_string(),
                };
                unavailable_bindings.insert(abstention.name.clone(), abstention.clone());
                annotation_budget.charge_abstention(&abstention)?;
                formula_abstentions.push(abstention);
                continue;
            }
            Err(error) => return Err(error),
        };
        unavailable_bindings.remove(&slot_name);
        kb.add_derived(derived);
        let clause = PredicateContributionClause::from_lr_expr(
            d.conclusion.clone(),
            slot_name,
            lower_cmp_op(d.op),
            lower_expr(&rhs_expanded, &formulas)?,
            d.lr,
        )
        .with_provenance(compose_provenance(d.prov.clone(), &rhs_chain));
        for source in rhs_chain {
            if !gate_formula_sources.contains(&source) {
                gate_formula_sources.push(source);
            }
        }
        kb.add_predicate_contribution(clause);
    }

    // Compile-time vocabulary enforcement (MYCIN-2026 M1 + M2). Two modes:
    //
    //   M2 (a `use` appears anywhere): enforcement is SCOPED by `use`. A
    //   top-level `use D` checks the top-level clauses against dictionary `D`;
    //   a rulebook's own `use D'` checks that rulebook against `D'` (falling
    //   back to a top-level `use`). A scope with no `use` is unchecked, and a
    //   `use` naming an undeclared dictionary is `UndefinedDictionary`. This is
    //   how a rulebook "written once" binds the vocabulary it reasons in.
    //
    //   M1 (no `use` anywhere): a declared dictionary (≥1 `define`) checks the
    //   WHOLE program against the union of all defines. Backward-compatible —
    //   programs with neither `use` nor `define` are entirely unchecked.
    // Use AST identities here because identical terms in different scopes
    // can have different declarations. Only ordered flags leave the lowerer.
    let mut declared_relations = HashSet::new();
    if program_contains_use(&program.statements) {
        let named_dicts: std::collections::HashMap<&str, &[Define]> = program
            .statements
            .iter()
            .filter_map(|s| match s {
                Statement::Dictionary { name, defines } => {
                    Some((name.as_str(), defines.as_slice()))
                }
                _ => None,
            })
            .collect();
        let resolve = |name: &str| -> Result<&[Define], LowerError> {
            named_dicts
                .get(name)
                .copied()
                .ok_or_else(|| LowerError::UndefinedDictionary {
                    name: name.to_string(),
                })
        };

        let top_use = first_use(&program.statements);
        // Top-level group: every top-level statement that isn't a rulebook.
        if let Some(d) = top_use {
            let defs = resolve(d)?;
            let top_clauses = program
                .statements
                .iter()
                .filter(|s| !matches!(s, Statement::Rulebook { .. }));
            enforce_vocabulary(
                top_clauses,
                defs,
                true,
                &formulas,
                &symbolics,
                &mut declared_relations,
            )?;
        }
        // Each rulebook is its own scope (its `use`, else the top-level `use`).
        for s in &program.statements {
            if let Statement::Rulebook { statements, .. } = s {
                if let Some(d) = first_use(statements).or(top_use) {
                    let defs = resolve(d)?;
                    let mut clauses: Vec<&Statement> = Vec::new();
                    flatten_clauses(statements, &mut clauses)?;
                    enforce_vocabulary(
                        clauses,
                        defs,
                        true,
                        &formulas,
                        &symbolics,
                        &mut declared_relations,
                    )?;
                }
            }
        }
    } else if !dictionary.is_empty() {
        enforce_vocabulary(
            flat.iter().copied(),
            &dictionary,
            false,
            &formulas,
            &symbolics,
            &mut declared_relations,
        )?;
    }
    let relation_queries = query_sources
        .into_iter()
        .map(|source| declared_relations.contains(&std::ptr::from_ref(source)))
        .collect();

    if binding_origins.is_some_and(|origins| binding_cursor != origins.len()) {
        return Err(LowerError::BindingOriginMismatch {
            detail: format!(
                "lowerer consumed {binding_cursor} parser binding origins, expected {}",
                binding_origins.map_or(0, |origins| origins.len())
            ),
        });
    }
    let computation_bindings = (0..kb.derived_bindings().len())
        .map(|index| computation_bindings.remove(&index))
        .collect();
    // Safety and stratification are properties of the whole rule set, so they
    // are checked once every statement (imports are already spliced in) has
    // been lowered.
    crate::safety::check_rules(&rule_shapes)?;

    Ok(LoweredProgram {
        kb,
        queries,
        relation_queries,
        range_lookups,
        state_machines,
        constraints,
        dictionary,
        gate_formula_sources,
        formula_abstentions,
        formula_executions,
        computation_bindings,
    })
}

/// Lower a surface [`SmGuard`] (ADJ-STATEMACHINE §2) to a [`LoweredGuard`]: the
/// subject through the shared [`lower_term`], and the optional comparison through
/// the shared [`lower_cmp_op`] + [`lower_expr`] — the SAME forms every predicate /
/// compute lowers to, so a guard introduces no new evaluator.
fn lower_sm_guard(
    g: &SmGuard,
    formulas: &HashMap<&str, &FormulaDef>,
) -> Result<LoweredGuard, LowerError> {
    Ok(LoweredGuard {
        subject: lower_term(&g.subject),
        comparison: g
            .comparison
            .as_ref()
            .map(|(op, e)| Ok::<_, LowerError>((lower_cmp_op(*op), lower_expr(e, formulas)?)))
            .transpose()?,
    })
}

/// Expand `rulebook` blocks into their constituent clause statements, in source
/// order. A rulebook is a *flat* named container, not a separate namespace — its
/// clauses lower into the KB as if written at top level (MYCIN-2026 M2).
///
/// Rulebooks may NOT nest: a `rulebook` directly inside another is a
/// [`LowerError::NestedRulebook`]. This keeps the expansion non-recursive (one
/// level only), so deeply-nested untrusted source cannot drive unbounded
/// recursion here, and it avoids ambiguous nested-`use` scoping (a nested
/// rulebook's own `use` would otherwise be silently dropped). The parser still
/// *parses* nesting; we reject it semantically at this single, well-defined
/// point.
fn flatten_clauses<'a>(
    statements: &'a [Statement],
    out: &mut Vec<&'a Statement>,
) -> Result<(), LowerError> {
    for s in statements {
        match s {
            Statement::Rulebook {
                name: outer,
                statements: inner,
            } => {
                for c in inner {
                    if let Statement::Rulebook {
                        name: inner_name, ..
                    } = c
                    {
                        return Err(LowerError::NestedRulebook {
                            outer: outer.clone(),
                            inner: inner_name.clone(),
                        });
                    }
                    out.push(c);
                }
            }
            other => out.push(other),
        }
    }
    Ok(())
}

/// Does any statement (at top level or inside a rulebook) `use` a dictionary?
/// Selects M2 scoped enforcement over M1 whole-program enforcement. Rulebooks
/// are flat (see [`flatten_clauses`]), so one level of descent suffices.
fn program_contains_use(statements: &[Statement]) -> bool {
    statements.iter().any(|s| match s {
        Statement::Use(_) => true,
        Statement::Rulebook { statements, .. } => {
            statements.iter().any(|i| matches!(i, Statement::Use(_)))
        }
        _ => false,
    })
}

/// The first `use <name>` directly in this statement list (does not descend into
/// rulebooks — a rulebook's own `use` is found by calling this on its body).
fn first_use(statements: &[Statement]) -> Option<&str> {
    statements.iter().find_map(|s| match s {
        Statement::Use(name) => Some(name.as_str()),
        _ => None,
    })
}

/// Verify vocabulary references and finding value domains. A named scope
/// with relation declarations also checks the predicates of asserted facts.
fn enforce_vocabulary<'a>(
    statements: impl IntoIterator<Item = &'a Statement>,
    dictionary: &[Define],
    named_scope: bool,
    formulas: &HashMap<&str, &FormulaDef>,
    symbolics: &HashMap<&str, &SymbolicDef>,
    declared_relations: &mut HashSet<*const AstTerm>,
) -> Result<(), LowerError> {
    use std::collections::HashMap;
    let dict: HashMap<&str, &DefineKind> = dictionary
        .iter()
        .map(|d| (d.name.as_str(), &d.kind))
        .collect();
    let check_relation_facts = named_scope
        && dict
            .values()
            .any(|kind| matches!(kind, DefineKind::Relation { .. }));

    let check_hypothesis = |t: &AstTerm| -> Result<(), LowerError> {
        let (functor, _) = term_functor_value(t);
        match dict.get(functor) {
            Some(DefineKind::Hypothesis) => Ok(()),
            _ => Err(LowerError::UndefinedTerm {
                name: functor.to_string(),
                expected: "hypothesis",
            }),
        }
    };
    let check_finding = |t: &AstTerm| -> Result<(), LowerError> {
        let (functor, value) = term_functor_value(t);
        match dict.get(functor) {
            Some(DefineKind::Finding { values }) => {
                if let Some(v) = value {
                    if !values.iter().any(|d| d == v) {
                        return Err(LowerError::ValueNotInDomain {
                            functor: functor.to_string(),
                            value: v.to_string(),
                            domain: values.clone(),
                        });
                    }
                }
                Ok(())
            }
            _ => Err(LowerError::UndefinedTerm {
                name: functor.to_string(),
                expected: "finding",
            }),
        }
    };

    // A query is valid if it names a defined HYPOTHESIS (the differential query)
    // OR a defined RELATION (a binding query, `? deficient_in(tay_sachs, $E)`).
    // Relational recall is the single-hop special case of the differential, so the
    // vocabulary check accepts either rather than forcing every query to be a
    // hypothesis.
    let check_query = |t: &AstTerm| -> Result<bool, LowerError> {
        let (functor, _) = term_functor_value(t);
        // A FORMULA APPLICATION query (`? bmi(body_mass, height)`) names a
        // registered formula, not a hypothesis or relation — accept it here so
        // the closed-vocabulary gate does not reject the very construct this
        // feature introduces. The formula's own parameter-scoping was checked at
        // registration. A `symbolic … for <var>` APPLICATION (ADJ-FORMULA-LIBRARIES
        // FL-10) is the same shape — accept it here too, for the same reason.
        if formulas.contains_key(functor) || symbolics.contains_key(functor) {
            return Ok(false);
        }
        match dict.get(functor) {
            Some(DefineKind::Relation { .. }) => Ok(true),
            _ => check_hypothesis(t).map(|()| false),
        }
    };

    for stmt in statements {
        match stmt {
            Statement::Prior { conclusion, .. } => check_hypothesis(conclusion)?,
            Statement::Query { conclusion } => {
                if check_query(conclusion)? {
                    declared_relations.insert(std::ptr::from_ref(conclusion));
                }
            }
            Statement::Contributes {
                evidence,
                conclusion,
                ..
            } => {
                check_hypothesis(conclusion)?;
                // Only term-evidence is a dictionary finding; a numeric
                // predicate references a valued slot, not a finding.
                if let Evidence::Term(t) = evidence {
                    check_finding(t)?;
                }
            }
            Statement::Interacts {
                evidence_set,
                conclusion,
                ..
            } => {
                check_hypothesis(conclusion)?;
                for t in evidence_set {
                    check_finding(t)?;
                }
            }
            Statement::Uncertain {
                domain, conclusion, ..
            } => {
                check_hypothesis(conclusion)?;
                for t in domain {
                    check_finding(t)?;
                }
            }
            Statement::Observe { term, .. } => check_finding(term)?,
            Statement::Relate { edge, .. } if check_relation_facts => {
                let (name, _) = term_functor_value(edge);
                if !matches!(dict.get(name), Some(DefineKind::Relation { .. })) {
                    return Err(LowerError::UndefinedTerm {
                        name: name.to_string(),
                        expected: "relation",
                    });
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The functor name and (if present) the single atom-argument value of a term:
/// `csf_glucose(low)` → (`csf_glucose`, Some(`low`)); `bacterial` → (`bacterial`,
/// None). A non-atom argument (number / nested) yields no value.
fn term_functor_value(t: &AstTerm) -> (&str, Option<&str>) {
    match t {
        AstTerm::Atom(s) => (s.as_str(), None),
        AstTerm::Compound { functor, args } => {
            let value = match args.first() {
                Some(AstTerm::Atom(v)) => Some(v.as_str()),
                _ => None,
            };
            (functor.as_str(), value)
        }
        AstTerm::Num(_) => ("", None),
        // A variable has no functor name; it never reaches vocabulary
        // enforcement (relate edges and queries with variables are not checked
        // against the finding/hypothesis dictionary).
        AstTerm::Var(_) => ("", None),
    }
}

/// Reject a likelihood ratio that the engine's `from_lr` constructors
/// would panic on (`lr <= 0`) or that is non-finite. Centralised so the
/// `contributes` and `interacts` paths share one guard.
fn check_lr(lr: f64) -> Result<(), LowerError> {
    if lr.is_finite() && lr > 0.0 {
        Ok(())
    } else {
        Err(LowerError::InvalidLikelihoodRatio { value: lr })
    }
}

/// Lower a surface [`NumLit`] to the engine's ground [`CoreNumber`] **without an `f64` hop**
/// (ADJ-EXACT-NUMBERS NX-2): `Int` becomes `Number::Int` (keeping the small-integer fast path),
/// and `Exact` becomes `Number::Exact`, carrying every written digit into the stored value.
fn lower_numlit(n: &NumLit) -> CoreTerm {
    match n {
        NumLit::Int(i) => core_int(*i),
        NumLit::Exact(d) => CoreTerm::Num(CoreNumber::Exact(d.clone())),
    }
}

/// Lower one [`crate::ast::TableCell`] (ADJ-TABLES RS-5) to a ground engine term.
/// The three cell kinds map 1:1 onto the engine's three ground term kinds; a cell
/// is never a variable or compound, so this is total and never fails.
fn lower_cell(cell: &crate::ast::TableCell) -> CoreTerm {
    match cell {
        crate::ast::TableCell::Number(x) => lower_numlit(x),
        crate::ast::TableCell::Atom(name) => core_atom(name),
        crate::ast::TableCell::Text(s) => CoreTerm::Str(s.clone()),
    }
}

/// A `relate` edge or `observe` finding states something about particular
/// things. One with a variable is true of everything, which lets a positive
/// literal "bind" a variable to nothing and so defeats the range restriction
/// on rules (`crate::safety`).
fn check_ground_fact(term: &AstTerm) -> Result<(), LowerError> {
    match term {
        AstTerm::Var(name) => Err(LowerError::UnsafeVariable {
            variable: format!("${name}"),
            position: "fact",
            rule_head: String::new(),
        }),
        AstTerm::Compound { args, .. } => args.iter().try_for_each(check_ground_fact),
        AstTerm::Atom(_) | AstTerm::Num(_) => Ok(()),
    }
}

fn lower_term(t: &AstTerm) -> CoreTerm {
    match t {
        AstTerm::Atom(name) => core_atom(name),
        AstTerm::Num(x) => lower_numlit(x),
        // A bare `Var` outside a query goal (e.g. inside a `relate` ground edge)
        // is unusual — ground edges have no variables — but lower it to a fresh
        // logic variable rather than panicking, so the engine treats it as an
        // unbound (anonymous) position.
        AstTerm::Var(name) => CoreTerm::Var(core_var(name)),
        AstTerm::Compound { functor, args } => {
            compound(functor, args.iter().map(lower_term).collect())
        }
    }
}

/// Lower a term that may contain logic variables, mapping equal variable *names*
/// to the SAME [`LogicVar`] within one scope (a single query goal). This makes a
/// repeated variable — `same($A, $A)` — unify consistently, the way Prolog
/// variables behave within a clause. Used for query goals; `relate` edges and
/// belief clauses use the var-free [`lower_term`].
fn lower_term_scoped(t: &AstTerm, vars: &mut HashMap<String, LogicVar>) -> CoreTerm {
    match t {
        AstTerm::Atom(name) => core_atom(name),
        AstTerm::Num(x) => lower_numlit(x),
        AstTerm::Var(name) => {
            let lv = vars
                .entry(name.clone())
                .or_insert_with(|| core_var(name))
                .clone();
            CoreTerm::Var(lv)
        }
        AstTerm::Compound { functor, args } => compound(
            functor,
            args.iter().map(|a| lower_term_scoped(a, vars)).collect(),
        ),
    }
}

/// Lower a surface `let` formula to the engine's [`ComputeExpr`].
fn lower_expr(
    expr: &ExprAst,
    formulas: &HashMap<&str, &FormulaDef>,
) -> Result<ComputeExpr, LowerError> {
    Ok(match expr {
        ExprAst::Ref(slot) => ComputeExpr::Ref(slot.clone()),
        ExprAst::Lit(x) => ComputeExpr::Lit(*x),
        ExprAst::ExactLit(NumLit::Int(value)) => {
            ComputeExpr::ExactLit(ExactRational::from_i128(*value as i128))
        }
        ExprAst::ExactLit(NumLit::Exact(value)) => {
            ComputeExpr::ExactLit(ExactRational::from_ratio(value.to_rational()))
        }
        ExprAst::Bin(op, a, b) => ComputeExpr::Bin(
            lower_arith_op(*op),
            Box::new(lower_expr(a, formulas)?),
            Box::new(lower_expr(b, formulas)?),
        ),
        // A comparison formula's final `a relop b` (FL-8) — reuses the exact
        // `ComputeExpr::Bin` shape every arithmetic op already lowers to; only
        // the operator differs (`lower_rel_op` instead of `lower_arith_op`).
        ExprAst::Compare(op, a, b) => ComputeExpr::Bin(
            lower_rel_op(*op),
            Box::new(lower_expr(a, formulas)?),
            Box::new(lower_expr(b, formulas)?),
        ),
        ExprAst::Abs(a) => ComputeExpr::Unary(ComputeOp::Abs, Box::new(lower_expr(a, formulas)?)),
        ExprAst::Floor(a) => ComputeExpr::Unary(ComputeOp::Floor, Box::new(lower_expr(a, formulas)?)),
        ExprAst::Ceil(a) => ComputeExpr::Unary(ComputeOp::Ceil, Box::new(lower_expr(a, formulas)?)),
        ExprAst::Round(a) => ComputeExpr::Unary(ComputeOp::Round, Box::new(lower_expr(a, formulas)?)),
        ExprAst::Trunc(a) => ComputeExpr::Unary(ComputeOp::Trunc, Box::new(lower_expr(a, formulas)?)),
        ExprAst::Sign(a) => ComputeExpr::Unary(ComputeOp::Sign, Box::new(lower_expr(a, formulas)?)),
        ExprAst::Call(f, a) => ComputeExpr::Unary(lower_named_fn(*f), Box::new(lower_expr(a, formulas)?)),
        // `round_to(x, n)` (NUM-6a): the precision-carrying narrowing. Lowers to the
        // distinct engine `Round` node (not a unary `ComputeOp`) so the precision `n`
        // and the default half-even mode ride along and the exact-path audit records
        // them (ADJ-NUMERIC-SUBSTRATE §4.1–§4.4). `n` was validated a non-negative
        // integer by the adapter.
        ExprAst::RoundTo(a, spec) => ComputeExpr::Round {
            spec: *spec,
            mode: bignum_core::RoundingMode::HalfEven,
            expr: Box::new(lower_expr(a, formulas)?),
        },
        // `to_scientific(x, figures)` (NUM-6c): the scientific-notation rendering. Lowers
        // to the distinct engine `ToScientific` node so the significant-figure count and
        // the default half-even mode ride along and the exact-path audit records both the
        // exact source and the rendered string (ADJ-NUMERIC-SUBSTRATE §4.1, §4.3).
        // `figures` was validated (≥ 1, within the cap; default applied) by the adapter.
        ExprAst::ToScientific(a, figures) => ComputeExpr::ToScientific {
            figures: *figures,
            mode: bignum_core::RoundingMode::HalfEven,
            expr: Box::new(lower_expr(a, formulas)?),
        },
        // `to_percent(x, places)` (NUM-6c): the percentage rendering. Lowers to the
        // distinct engine `ToPercent` node so the decimal-place count and the default
        // half-even mode ride along and the exact-path audit records both the exact
        // source ratio and the rendered `d.dd%` string (ADJ-NUMERIC-SUBSTRATE §4.1, §4.3).
        ExprAst::ToPercent(a, places) => ComputeExpr::ToPercent {
            places: *places,
            mode: bignum_core::RoundingMode::HalfEven,
            expr: Box::new(lower_expr(a, formulas)?),
        },
        // `to_currency(x, code, places)` (NUM-6c): the money rendering. Lowers to the
        // distinct engine `ToCurrency` node so the currency code, the decimal-place count,
        // and the default half-even mode ride along and the exact-path audit records both
        // the exact source amount and the rendered `CODE d.dd` string.
        ExprAst::ToCurrency(a, code, places) => ComputeExpr::ToCurrency {
            code: code.clone(),
            places: *places,
            mode: bignum_core::RoundingMode::HalfEven,
            expr: Box::new(lower_expr(a, formulas)?),
        },
        ExprAst::Call2(f, a, b) => ComputeExpr::Bin(
            lower_bin_fn(*f),
            Box::new(lower_expr(a, formulas)?),
            Box::new(lower_expr(b, formulas)?),
        ),
        // The AMBIGUITY GATE. `factor` lists `agg` before `apply`, so this node
        // exists because the grammar chose "aggregate the slot" without knowing
        // what the program declares. If a FORMULA of the same name is in scope,
        // the same text also reads as a call of that formula, and the grammar's
        // choice silently won — yielding the slot's aggregate instead of the
        // arity error the call deserved, with any `requires` guard on that
        // formula never running. Reject rather than pick.
        //
        // This is the single construction site for `ComputeExpr::Agg`, so the
        // check is co-total with the emitter by construction rather than by a
        // separate walk that could miss a position.
        ExprAst::Agg(op, slot) => {
            let keyword = agg_keyword(*op);
            if formulas.contains_key(keyword) {
                return Err(LowerError::AggregationShadowsFormula {
                    keyword: keyword.to_string(),
                    slot: slot.clone(),
                });
            }
            ComputeExpr::Agg(lower_agg_op(*op), slot.clone())
        }
        // A formula application (RS-1) is never lowered directly: it is expanded
        // away by [`expand_applies`] BEFORE `lower_expr` runs, so a fully-expanded
        // expression contains no `Apply`. This arm exists only to keep the match
        // total; should a lowering site ever forget to expand, it lowers to a
        // reference on a poisoned slot name so `compute` fails cleanly with
        // `UnknownSlot` rather than silently miscomputing — never a panic, never a
        // wrong number.
        ExprAst::Apply(name, _) => {
            ComputeExpr::Ref(format!("<unexpanded formula application: {name}>"))
        }
    })
}

fn lower_bin_fn(f: BinFn) -> ComputeOp {
    match f {
        BinFn::Min => ComputeOp::Min2,
        BinFn::Max => ComputeOp::Max2,
        BinFn::Gcd => ComputeOp::Gcd,
        BinFn::Lcm => ComputeOp::Lcm,
    }
}

fn lower_named_fn(f: NamedFn) -> ComputeOp {
    match f {
        NamedFn::Sin => ComputeOp::Sin,
        NamedFn::Cos => ComputeOp::Cos,
        NamedFn::Tan => ComputeOp::Tan,
        NamedFn::Ln => ComputeOp::Ln,
        NamedFn::Log => ComputeOp::Log,
        NamedFn::Exp => ComputeOp::Exp,
        NamedFn::Asin => ComputeOp::Asin,
        NamedFn::Acos => ComputeOp::Acos,
        NamedFn::Atan => ComputeOp::Atan,
        NamedFn::Sinh => ComputeOp::Sinh,
        NamedFn::Cosh => ComputeOp::Cosh,
        NamedFn::Tanh => ComputeOp::Tanh,
        NamedFn::Cot => ComputeOp::Cot,
        NamedFn::Sec => ComputeOp::Sec,
        NamedFn::Csc => ComputeOp::Csc,
    }
}

fn lower_arith_op(op: ArithOp) -> ComputeOp {
    match op {
        ArithOp::Add => ComputeOp::Add,
        ArithOp::Sub => ComputeOp::Sub,
        ArithOp::Mul => ComputeOp::Mul,
        ArithOp::Div => ComputeOp::Div,
        ArithOp::Pow => ComputeOp::Pow,
        ArithOp::Mod => ComputeOp::Mod,
    }
}

/// The [`ExprAst::Compare`] counterpart of [`lower_arith_op`] — the same
/// [`RelOp`] `constrain`/`sm_guard` already lower, here feeding a formula's
/// `ComputeExpr::Bin` instead of a `Statement::Constrain`.
fn lower_rel_op(op: RelOp) -> ComputeOp {
    match op {
        RelOp::Ge => ComputeOp::CmpGe,
        RelOp::Le => ComputeOp::CmpLe,
        RelOp::Gt => ComputeOp::CmpGt,
        RelOp::Lt => ComputeOp::CmpLt,
        RelOp::Eq => ComputeOp::CmpEq,
        RelOp::Ne => ComputeOp::CmpNe,
    }
}

/// The surface keyword that produced an [`AggOp`] — the inverse of
/// `agg_op_from_keyword`. Exhaustive by construction, so a new aggregation
/// cannot be added without giving it a keyword here.
fn agg_keyword(op: AggOp) -> &'static str {
    match op {
        AggOp::Sum => "sum",
        AggOp::Count => "count",
        AggOp::Min => "min",
        AggOp::Max => "max",
        AggOp::Avg => "avg",
    }
}

fn lower_agg_op(op: AggOp) -> ComputeOp {
    match op {
        AggOp::Sum => ComputeOp::Sum,
        AggOp::Count => ComputeOp::Count,
        AggOp::Min => ComputeOp::Min,
        AggOp::Max => ComputeOp::Max,
        AggOp::Avg => ComputeOp::Avg,
    }
}

/// Map the surface comparison operator to the engine's [`EngineCmpOp`].
fn lower_cmp_op(op: CmpOp) -> EngineCmpOp {
    match op {
        CmpOp::Ge => EngineCmpOp::Ge,
        CmpOp::Le => EngineCmpOp::Le,
        CmpOp::Gt => EngineCmpOp::Gt,
        CmpOp::Lt => EngineCmpOp::Lt,
        CmpOp::Eq => EngineCmpOp::Eq,
    }
}

/// The longest annotation key, in bytes (ADJ-ANNOTATIONS section 3).
pub const MAX_ANNOTATION_KEY_BYTES: usize = 64;
/// The longest annotation value, in bytes.
pub const MAX_ANNOTATION_VALUE_BYTES: usize = 4 * 1024;
/// The most annotations one element may end up with. A table row's count
/// includes what it inherits from its table.
pub const MAX_ANNOTATIONS_PER_ELEMENT: usize = 32;
/// The most annotation bytes (keys plus values) one program may store, counted
/// on every provenance the lowerer builds: after a table's annotations are
/// copied onto each row, and once per formula application.
pub const MAX_PROGRAM_ANNOTATION_BYTES: usize = 16 * 1024 * 1024;

/// Which annotation bound was exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationBound {
    KeyBytes,
    ValueBytes,
    PerElement,
    ProgramBytes,
}

/// The running total of stored annotation bytes for one program.
///
/// Why a running total: per-element limits alone do not stop a small file from
/// expanding. A table may carry 32 values of 4 KiB and then ten thousand rows,
/// each of which gets its own copy. So every copy is charged BEFORE it is
/// stored. A `Cell` lets the one total be shared by reference through the
/// recursive formula expansion.
#[derive(Debug, Default)]
pub(crate) struct AnnotationBudget {
    used: std::cell::Cell<usize>,
}

impl AnnotationBudget {
    fn charge(&self, provenance: &Provenance) -> Result<(), LowerError> {
        let bytes: usize = provenance
            .annotations
            .iter()
            .map(|(k, v)| k.len() + v.len())
            .sum();
        let total = self.used.get().saturating_add(bytes);
        if total > MAX_PROGRAM_ANNOTATION_BYTES {
            return Err(LowerError::AnnotationBound {
                bound: AnnotationBound::ProgramBytes,
            });
        }
        self.used.set(total);
        Ok(())
    }

    /// Charge every annotation map an abstention carries, each time one is
    /// recorded.
    ///
    /// An abstention is copied whole onto every later binding or query that
    /// depends on it (`let a1 = bad + 1`, thousands of times over), so the
    /// copies cost memory and output even though no formula was applied again.
    /// Charging here keeps those copies inside the same program bound.
    fn charge_abstention(&self, abstention: &FormulaAbstention) -> Result<(), LowerError> {
        self.charge(&abstention.provenance)?;
        for guard in &abstention.guards {
            self.charge(&guard.provenance)?;
        }
        for application in &abstention.formula_sequence {
            self.charge(&application.provenance)?;
        }
        Ok(())
    }
}

/// Add one authored annotation to an element's map, fail-closed.
///
/// `written` is the set of keys THIS element (or row block) has written, so a
/// repeat is an error while a row block may still override its table's key.
fn add_annotation(
    into: &mut BTreeMap<String, String>,
    written: &mut BTreeSet<String>,
    key: &str,
    value: &str,
) -> Result<(), LowerError> {
    let bound = |bound| Err(LowerError::AnnotationBound { bound });
    // Length first: everything after this may echo the key.
    if key.len() > MAX_ANNOTATION_KEY_BYTES {
        return bound(AnnotationBound::KeyBytes);
    }
    if value.len() > MAX_ANNOTATION_VALUE_BYTES {
        return bound(AnnotationBound::ValueBytes);
    }
    if !written.insert(key.to_string()) {
        return Err(LowerError::DuplicateAnnotation {
            name: key.to_string(),
        });
    }
    into.insert(key.to_string(), value.to_string());
    if into.len() > MAX_ANNOTATIONS_PER_ELEMENT {
        return bound(AnnotationBound::PerElement);
    }
    Ok(())
}

/// Fold a table row's OWN `{ … }` provenance block over the table's envelope
/// (ADJ-TABLES RS-5e), producing the provenance stamped on *that row's* fact.
///
/// ## Why a row needs its own provenance
///
/// A table carries one `source`/`locator`/`trust` envelope. With six bands and one
/// envelope, **every** answer — in every band — quotes the same sentence. That is an
/// accounting error: the audit trail asserts a fact and cites a span that does not
/// defend it. A range lookup makes it glaring (the selected row is explicit in the
/// audit), but it was equally wrong for exact lookup all along.
///
/// ## Override, don't replace
///
/// The row's fields are folded **over** the envelope rather than replacing it, so a
/// row supplies only what differs — usually just the `source` span of its own cell —
/// and inherits the shared `locator` and `trust`. That keeps the common case terse
/// (one `source` per row, one `locator` for the page) and means an empty block is
/// exactly the old behaviour. Corroborating `cites` are *appended* to the envelope's,
/// since they are additional independent support, not a correction.
///
/// Duplicate keys **within one row block** are the same clean error they are anywhere
/// else (`source` twice in one block is a typo, not an override of itself).
/// Apply one pinned quote to a provenance, fail-closed.
///
/// Both the table-row path and the envelope path funnel through here so the
/// two stay identical by construction: the snapshot must parse to a 64-char
/// SHA-256 and the text must carry visible content, else
/// [`LowerError::MalformedQuotePin`]. A pin that names a snapshot but
/// carries no checkable text is malformed, not a silent partial.
fn apply_quote_pin(
    prov: &Provenance,
    text: &str,
    byte_offset: usize,
    snapshot_hex: &str,
) -> Result<Provenance, LowerError> {
    let hash = ContentHash::from_hex(snapshot_hex).ok_or(LowerError::MalformedQuotePin {
        reason: "snapshot must be a 64-character lowercase SHA-256 hex string",
    })?;
    let with = prov.clone().with_quote(text, Some(byte_offset), Some(hash));
    if with.quote.is_unmigrated() {
        return Err(LowerError::MalformedQuotePin {
            reason: "quote text has no visible content to anchor",
        });
    }
    Ok(with)
}

fn row_provenance(
    table: &Provenance,
    row_annotations: &[Annotation],
    budget: &AnnotationBudget,
) -> Result<Provenance, LowerError> {
    if row_annotations.is_empty() {
        budget.charge(table)?;
        return Ok(table.clone());
    }
    let mut prov = table.clone();
    let (mut saw_source, mut saw_locator) = (false, false);
    let mut written = BTreeSet::new();
    for a in row_annotations {
        match a {
            Annotation::Source(s) => {
                if saw_source {
                    return Err(LowerError::DuplicateAnnotation {
                        name: "source".to_string(),
                    });
                }
                saw_source = true;
                prov.source = s.clone();
            }
            Annotation::Locator(s) => {
                if saw_locator {
                    return Err(LowerError::DuplicateAnnotation {
                        name: "locator".to_string(),
                    });
                }
                saw_locator = true;
                prov.locator = Some(s.clone());
            }
            // Key by key over the table's map: the row's `@trust` replaces
            // the table's `@trust` and leaves its other keys alone.
            Annotation::Meta { key, value } => {
                add_annotation(&mut prov.annotations, &mut written, key, value)?;
            }
            Annotation::Cites { source, locator } => {
                prov.corroborations
                    .push(Citation::new(source.clone(), locator.clone()));
            }
            Annotation::Quote {
                text,
                byte_offset,
                snapshot_hex,
            } => {
                // A row may pin its OWN span (RS-4 PR-D4). Same fail-closed
                // well-formedness checks as the envelope path; a row that does
                // not pin simply inherits whatever the table envelope pinned.
                prov = apply_quote_pin(&prov, text, *byte_offset, snapshot_hex)?;
            }
        }
    }
    budget.charge(&prov)?;
    Ok(prov)
}

/// One element's authored envelope as a [`Provenance`], charged against the
/// program's annotation budget.
fn annotations_to_provenance(
    annotations: &[Annotation],
    budget: &AnnotationBudget,
) -> Result<Provenance, LowerError> {
    let prov = envelope_provenance(annotations)?;
    budget.charge(&prov)?;
    Ok(prov)
}

fn envelope_provenance(annotations: &[Annotation]) -> Result<Provenance, LowerError> {
    let mut source: Option<String> = None;
    let mut locator: Option<String> = None;
    // The author's own metadata. Nothing below this line reads it.
    let mut meta = BTreeMap::new();
    let mut written = BTreeSet::new();
    // ADJ-A9: corroborating citations are REPEATABLE — accumulate in source
    // order rather than rejecting duplicates.
    let mut corroborations: Vec<Citation> = Vec::new();
    // RS-4 PR-D4: a single optional pinned quote (verbatim text, byte offset,
    // snapshot hash). Applied after the base provenance is built.
    let mut quote_pin: Option<(String, usize, String)> = None;

    for a in annotations {
        match a {
            Annotation::Source(s) => {
                if source.is_some() {
                    return Err(LowerError::DuplicateAnnotation {
                        name: "source".to_string(),
                    });
                }
                source = Some(s.clone());
            }
            Annotation::Locator(s) => {
                if locator.is_some() {
                    return Err(LowerError::DuplicateAnnotation {
                        name: "locator".to_string(),
                    });
                }
                locator = Some(s.clone());
            }
            Annotation::Meta { key, value } => {
                add_annotation(&mut meta, &mut written, key, value)?;
            }
            Annotation::Cites { source, locator } => {
                corroborations.push(Citation::new(source.clone(), locator.clone()));
            }
            Annotation::Quote {
                text,
                byte_offset,
                snapshot_hex,
            } => {
                if quote_pin.is_some() {
                    return Err(LowerError::DuplicateAnnotation {
                        name: "quote".to_string(),
                    });
                }
                quote_pin = Some((text.clone(), *byte_offset, snapshot_hex.clone()));
            }
        }
    }

    let mut prov = Provenance::new(source.unwrap_or_default(), locator);
    prov.annotations = meta;
    // ADJ-A9: attach any corroborating citations (documentary only — they do
    // not change the LR arithmetic, only what the audit trail can list).
    prov.corroborations = corroborations;

    // RS-4 PR-D4 (§E.3.1): apply a pinned quote, if one was written. The
    // hex must parse to a 64-char SHA-256, and the text must carry visible
    // content — both are FAIL-CLOSED here so a malformed pin never reaches the
    // engine as a half-built `Verbatim` span. The *anchored* check (does the
    // text really sit at `byte_offset` in the snapshot?) runs later, once the
    // program's snapshot bundle is resolvable — a hand-authored offset that
    // doesn't verify is caught there, not silently trusted.
    if let Some((text, byte_offset, snapshot_hex)) = quote_pin {
        prov = apply_quote_pin(&prov, &text, byte_offset, &snapshot_hex)?;
    }

    Ok(prov)
}

/// Lower only a formula's provenance envelope, without registering or executing it.
///
/// Audit tooling uses this to join a parser-backed formula declaration to the
/// exact provenance object retained by the computation plan. It deliberately
/// shares the lowerer's validation path instead of reproducing annotation rules.
pub(crate) fn formula_provenance(fd: &FormulaDef) -> Result<Provenance, LowerError> {
    validate_formula(fd)?;
    annotations_to_provenance(&fd.annotations, &AnnotationBudget::default())
}

// ---------------------------------------------------------------------------
// Formula libraries (ADJ-FORMULA-LIBRARIES rung-0)
// ---------------------------------------------------------------------------

/// Validate a `formula` at registration time: (1) **parameter-scoping** — every
/// identifier leaf in the body must name a declared parameter, so a stray
/// identifier is a clean compile error rather than a silent mis-binding at apply
/// time; and (2) the **provenance-required lint** — a shipped formula must carry
/// a non-empty `source`, mirroring the recall-library adversarial write gate.
fn validate_formula(fd: &FormulaDef) -> Result<(), LowerError> {
    // (0) The RESERVED-NAME gate, checked before anything else. `expand_rec`
    // dispatches the five runtime built-ins by NAME before it consults the user
    // formula map, so a formula that reuses one of those names is dead on
    // arrival: every `to_percent(x)` in the program would reach the built-in,
    // never this body, and never this body's `requires` guards. Rejecting the
    // definition removes the collision rather than leaving it to be resolved
    // silently at each call site.
    //
    // Scope, stated precisely: this gate closes the DECLARATION side. A formula
    // that survives it cannot be wholly unreachable. The call side is closed
    // separately, at the `ExprAst::Agg` arm of `lower_expr`; the two together
    // are what make "a declared guard runs before its body" hold.
    if is_runtime_builtin_formula(&fd.name) {
        return Err(LowerError::ReservedFormulaName {
            formula: fd.name.clone(),
        });
    }
    // (0b) The same hole one layer earlier, in the GRAMMAR rather than the
    // lowerer. `factor` lists `agg` before `apply`, and
    // `agg = ("sum"|"count"|"min"|"max"|"avg") LPAREN IDENT RPAREN` — so a
    // ONE-identifier call of an aggregation keyword becomes an `ExprAst::Agg`
    // over a slot at PARSE time. It never becomes an `Apply`, so it never
    // reaches the formula map or `enforce_preconditions`, and a one-parameter
    // `formula sum(x) … requires nonzero(x)` is unreachable exactly the way a
    // built-in-named one is.
    //
    // The check is arity-aware because the collision is: only an arity-1
    // declaration can be swallowed, since `agg` matches exactly one identifier
    // argument. The shipped `formula sum(addend_one, addend_two)` in
    // `arithmetic.adj` takes two and is reached normally, so it stays legal.
    // (Arity 1 is also reachable from `predicate`/`sm_guard`/`? query`
    // positions, which use `apply` directly rather than `factor`. Rejecting it
    // anyway is deliberate: a name that means "apply this formula" in one
    // position and "aggregate this slot" in another is a footgun regardless of
    // which position happens to be reached first.)
    //
    // The CALL side of the same ambiguity — a wrong-arity `sum(a)` against a
    // two-parameter `sum` — is handled at the `ExprAst::Agg` arm of `lower_expr`
    // ([`LowerError::AggregationShadowsFormula`]), which is the single place the
    // engine's aggregation node is built. Between the two, a guarded formula can
    // be neither declared unreachable nor called through a path that skips its
    // guards.
    if fd.params.len() == 1 && crate::adapter::agg_op_from_keyword(&fd.name).is_some() {
        return Err(LowerError::ReservedFormulaName {
            formula: fd.name.clone(),
        });
    }
    // Scope grows LEFT-TO-RIGHT (RS-2): the parameters are in scope everywhere;
    // each `let`-step may reference the parameters plus any EARLIER step's name,
    // and after a step it binds its own name; the final body may reference the
    // parameters plus ALL step names. An identifier that resolves to none of
    // these is a clean free-variable error.
    let mut in_scope: std::collections::HashSet<String> = fd.params.iter().cloned().collect();
    let check =
        |expr: &ExprAst, scope: &std::collections::HashSet<String>| -> Result<(), LowerError> {
            validate_formula_expr_depth(expr)?;
            let mut refs = Vec::new();
            collect_refs(expr, &mut refs);
            for r in refs {
                if !scope.contains(&r) {
                    return Err(LowerError::FormulaFreeVariable {
                        formula: fd.name.clone(),
                        variable: r,
                    });
                }
            }
            Ok(())
        };
    for step in &fd.steps {
        check(&step.expr, &in_scope)?;
        in_scope.insert(step.name.clone());
    }
    check(&fd.body, &in_scope)?;
    // Preconditions are gates over CALLER-BOUND PARAMETERS. Formula-local
    // `let` names do not exist until body materialization and therefore are not
    // in scope here. The surface shape is generic; execution is deliberately a
    // closed set so an unknown predicate can never be treated as truthy.
    let parameter_scope: std::collections::HashSet<String> = fd.params.iter().cloned().collect();
    for precondition in &fd.preconditions {
        match precondition.predicate.as_str() {
            "nonzero" => {
                if precondition.arguments.len() != 1 {
                    return Err(LowerError::FormulaPreconditionArity {
                        formula: fd.name.clone(),
                        predicate: precondition.predicate.clone(),
                        expected: 1,
                        got: precondition.arguments.len(),
                    });
                }
            }
            _ => {
                return Err(LowerError::FormulaUnknownPrecondition {
                    formula: fd.name.clone(),
                    predicate: precondition.predicate.clone(),
                })
            }
        }
        for argument in &precondition.arguments {
            check(argument, &parameter_scope)?;
            if contains_formula_application(argument) {
                return Err(LowerError::FormulaPreconditionApplicationUnsupported {
                    formula: fd.name.clone(),
                    predicate: precondition.predicate.clone(),
                });
            }
        }
    }
    // Reuse the shared provenance path (the same relate/rule/prior use), then
    // enforce that the primary `source` span is non-empty.
    let prov = envelope_provenance(&fd.annotations)?;
    if prov.source.trim().is_empty() {
        return Err(LowerError::FormulaMissingProvenance {
            formula: fd.name.clone(),
        });
    }
    Ok(())
}

/// Validate a `symbolic … for <var>` clause (ADJ-FORMULA-LIBRARIES FL-10 §3D),
/// mirroring [`validate_formula`]'s shape but over the smaller rung-0 surface:
/// no `requires`, no runtime-builtin-name collision (a `symbolic` is never
/// looked up by the aggregation/built-in dispatch a `formula` name can shadow),
/// and one extra check `formula` has no analogue for — the solve-for target
/// must not double as a parameter.
fn validate_symbolic(sd: &SymbolicDef) -> Result<(), LowerError> {
    if sd.params.iter().any(|p| p == &sd.solve_for) {
        return Err(LowerError::SymbolicTargetIsParameter {
            symbolic: sd.name.clone(),
            variable: sd.solve_for.clone(),
        });
    }
    // Scope, for FREE-VARIABLE purposes only: every parameter, plus the target
    // itself (the equation is precisely what DEFINES the target — it is the one
    // identifier legally present that is not a caller-bound parameter).
    let mut scope: HashSet<String> = sd.params.iter().cloned().collect();
    scope.insert(sd.solve_for.clone());
    for side in [&sd.lhs, &sd.rhs] {
        validate_formula_expr_depth(side)?;
        if contains_formula_application(side) {
            return Err(LowerError::SymbolicApplicationUnsupported {
                symbolic: sd.name.clone(),
            });
        }
        let mut refs = Vec::new();
        collect_refs(side, &mut refs);
        for r in refs {
            if !scope.contains(&r) {
                return Err(LowerError::SymbolicFreeVariable {
                    symbolic: sd.name.clone(),
                    variable: r,
                });
            }
        }
    }
    let prov = envelope_provenance(&sd.annotations)?;
    if prov.source.trim().is_empty() {
        return Err(LowerError::SymbolicMissingProvenance {
            symbolic: sd.name.clone(),
        });
    }
    Ok(())
}

fn contains_formula_application(expr: &ExprAst) -> bool {
    let mut pending = vec![expr];
    while let Some(node) = pending.pop() {
        match node {
            ExprAst::Apply(_, _) => return true,
            ExprAst::Bin(_, left, right)
            | ExprAst::Call2(_, left, right)
            | ExprAst::Compare(_, left, right) => {
                pending.push(right);
                pending.push(left);
            }
            ExprAst::Abs(inner)
            | ExprAst::Floor(inner)
            | ExprAst::Ceil(inner)
            | ExprAst::Round(inner)
            | ExprAst::RoundTo(inner, _)
            | ExprAst::ToScientific(inner, _)
            | ExprAst::ToPercent(inner, _)
            | ExprAst::ToCurrency(inner, _, _)
            | ExprAst::Trunc(inner)
            | ExprAst::Sign(inner)
            | ExprAst::Call(_, inner) => pending.push(inner),
            ExprAst::Ref(_) | ExprAst::Lit(_) | ExprAst::ExactLit(_) | ExprAst::Agg(_, _) => {}
        }
    }
    false
}

/// Collect every identifier leaf of an [`ExprAst`] — a [`ExprAst::Ref`] name or
/// an [`ExprAst::Agg`] slot — into `out`. Used by [`validate_formula`] to check
/// parameter-scoping. Numbers and operators contribute no identifiers.
fn collect_refs(expr: &ExprAst, out: &mut Vec<String>) {
    let mut pending = vec![expr];
    while let Some(expr) = pending.pop() {
        match expr {
            ExprAst::Ref(name) => out.push(name.clone()),
            ExprAst::Agg(_, slot) => out.push(slot.clone()),
            ExprAst::Lit(_) | ExprAst::ExactLit(_) => {}
            ExprAst::Bin(_, a, b) | ExprAst::Call2(_, a, b) | ExprAst::Compare(_, a, b) => {
                pending.push(b);
                pending.push(a);
            }
            ExprAst::Abs(a)
            | ExprAst::Floor(a)
            | ExprAst::Ceil(a)
            | ExprAst::Round(a)
            | ExprAst::RoundTo(a, _)
            | ExprAst::ToScientific(a, _)
            | ExprAst::ToPercent(a, _)
            | ExprAst::ToCurrency(a, _, _)
            | ExprAst::Trunc(a)
            | ExprAst::Sign(a)
            | ExprAst::Call(_, a) => pending.push(a),
            // A formula application's callee NAME is a formula reference, not an
            // identifier leaf — so it is NOT a candidate free variable (parameter
            // scoping only constrains the value leaves). Only its ARGUMENTS carry
            // identifier leaves that must resolve to declared parameters. (Whether the
            // callee name resolves to a known formula is checked at APPLY time, not
            // here, so a formula may legally reference a sibling declared later in the
            // same book — forward references resolve in the expansion pass.)
            ExprAst::Apply(_, args) => {
                pending.extend(args.iter().rev());
            }
        }
    }
}

fn validate_formula_expr_depth(expr: &ExprAst) -> Result<(), LowerError> {
    let mut pending = vec![(expr, 0_usize)];
    while let Some((node, depth)) = pending.pop() {
        let child_depth = match node {
            ExprAst::Bin(_, _, _)
            | ExprAst::Call2(_, _, _)
            | ExprAst::Compare(_, _, _)
            | ExprAst::Abs(_)
            | ExprAst::Floor(_)
            | ExprAst::Ceil(_)
            | ExprAst::Round(_)
            | ExprAst::RoundTo(_, _)
            | ExprAst::ToScientific(_, _)
            | ExprAst::ToPercent(_, _)
            | ExprAst::ToCurrency(_, _, _)
            | ExprAst::Trunc(_)
            | ExprAst::Sign(_)
            | ExprAst::Call(_, _)
            | ExprAst::Apply(_, _) => Some(descend(depth)?),
            ExprAst::Ref(_) | ExprAst::Lit(_) | ExprAst::ExactLit(_) | ExprAst::Agg(_, _) => None,
        };
        let Some(child_depth) = child_depth else {
            continue;
        };
        match node {
            ExprAst::Bin(_, left, right)
            | ExprAst::Call2(_, left, right)
            | ExprAst::Compare(_, left, right) => {
                pending.push((right, child_depth));
                pending.push((left, child_depth));
            }
            ExprAst::Abs(inner)
            | ExprAst::Floor(inner)
            | ExprAst::Ceil(inner)
            | ExprAst::Round(inner)
            | ExprAst::RoundTo(inner, _)
            | ExprAst::ToScientific(inner, _)
            | ExprAst::ToPercent(inner, _)
            | ExprAst::ToCurrency(inner, _, _)
            | ExprAst::Trunc(inner)
            | ExprAst::Sign(inner)
            | ExprAst::Call(_, inner) => pending.push((inner, child_depth)),
            ExprAst::Apply(_, arguments) => {
                pending.extend(arguments.iter().rev().map(|arg| (arg, child_depth)));
            }
            ExprAst::Ref(_) | ExprAst::Lit(_) | ExprAst::ExactLit(_) | ExprAst::Agg(_, _) => {}
        }
    }
    Ok(())
}

fn unavailable_expression(
    expr: &ExprAst,
    unavailable: &HashMap<String, FormulaAbstention>,
) -> Option<FormulaAbstention> {
    let mut refs = Vec::new();
    collect_refs(expr, &mut refs);
    refs.into_iter()
        .find_map(|name| unavailable.get(&name).cloned())
}

fn unavailable_query_argument(
    goal: &AstTerm,
    unavailable: &HashMap<String, FormulaAbstention>,
) -> Option<FormulaAbstention> {
    let AstTerm::Compound { args, .. } = goal else {
        return None;
    };
    args.iter().find_map(|argument| match argument {
        AstTerm::Atom(name) => unavailable.get(name).cloned(),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Formula-application composition (ADJ-RULE-SUBSTRATE RS-1)
// ---------------------------------------------------------------------------

/// Maximum formula-application nesting depth. Mirrors the arithmetic evaluator's
/// own [`logic_engine::compute::MAX_EVAL_DEPTH`] (=256): a genuine composed
/// formula (`ratio = quotient(…)`, `cockcroft_gault = quotient(product(…), …)`)
/// is a handful of applications deep, so this is a **safety backstop** — not a
/// modelling constraint — against a self- or mutually-recursive formula
/// (`formula f(x) = f(x)`) expanding forever. Exceeding it is a clean, typed
/// [`LowerError::FormulaRecursionTooDeep`], never a stack overflow.
const FORMULA_MAX_APPLY_DEPTH: usize = 256;

/// Maximum TOTAL number of AST nodes a single formula application may expand into
/// (ADJ-RULE-SUBSTRATE RS-1). This is the size guard that the depth guard
/// ([`FORMULA_MAX_APPLY_DEPTH`]) cannot subsume: a body that names a parameter
/// more than once (`g(x) = x * x`) duplicates the bound subtree on substitution,
/// so composing such formulas grows the expanded tree exponentially (`2ⁿ`) while
/// depth grows linearly. Charged on every substituted / emitted node and checked
/// BEFORE a duplicated subtree is materialised, so an adversarial formulabook
/// bails in microseconds instead of OOMing. 10_000 nodes is orders of magnitude
/// more than any legitimate composed clinical formula needs (they are a handful of
/// applications deep) yet a negligible fraction of the exponential blow-up.
const FORMULA_MAX_EXPANSION_NODES: usize = 10_000;

/// The largest `n` accepted by the `round_to(x, n)` built-in (NUM-6a). A DoS
/// guard: rounding an exact rational to `n` decimal places materializes up to `n`
/// digits, so an unbounded `n` (`round_to(x, 1000000000)`) would ask the exact
/// path for a gigabyte-scale mantissa. 100 places is far beyond the engine's own
/// default precision (256 bits ≈ 77 significant digits, ADJ-NUMERIC-SUBSTRATE §3)
/// and any real measurement, so the cap constrains only pathological inputs.
const MAX_ROUND_PLACES: u32 = 100;

fn expression_literal_f64(expr: &ExprAst) -> Option<f64> {
    match expr {
        ExprAst::Lit(value) => Some(*value),
        ExprAst::ExactLit(value) => Some(value.to_f64_lossy()),
        _ => None,
    }
}

fn bounded_precision_literal(expr: &ExprAst, minimum: f64) -> Option<u32> {
    let value = expression_literal_f64(expr)?;
    (value.fract() == 0.0 && value >= minimum && value <= MAX_ROUND_PLACES as f64)
        .then_some(value as u32)
}

/// The significant-figure count `to_scientific(x)` uses when the surface omits it
/// (NUM-6c). Six is the conventional default mantissa precision for scientific
/// notation (`6.02214e23`) and comfortably inside [`MAX_ROUND_PLACES`]; an explicit
/// `to_scientific(x, n)` overrides it. The default is applied here at lowering, so the
/// engine node always carries a concrete `figures` count and the audit records what was
/// used regardless of whether the writer stated it.
const DEFAULT_SCI_FIGURES: u32 = 6;

/// The decimal-place count `to_percent(x)` uses when the surface omits it (NUM-6c). Two
/// is the conventional default for a formatted percentage (`"33.33%"`) and matches the
/// precision-sensitive framing of §4 (the `$100M-per-point` case); an explicit
/// `to_percent(x, n)` overrides it. Applied at lowering, so the engine node always carries
/// a concrete `places` count and the audit records what was used. Unlike the significant-
/// figure ops, `places = 0` is a valid explicit argument (`to_percent(x, 0) = "50%"`).
const DEFAULT_PERCENT_PLACES: u32 = 2;

/// The decimal-place count `to_currency(x, code)` uses when the surface omits it (NUM-6c).
/// Two is the common minor-unit precision (cents, pence) and matches the ISO-4217 default
/// for the major currencies; an explicit `to_currency(x, code, n)` overrides it (e.g. `0`
/// for JPY, `3` for KWD). Applied at lowering, so the engine node always carries a concrete
/// `places` count and the audit records what was used. `places = 0` is a valid argument.
const DEFAULT_CURRENCY_PLACES: u32 = 2;

/// Maximum AST-nesting depth the expansion/substitution/clone walkers may descend
/// in a single expression (ADJ-RULE-SUBSTRATE RS-1). The node budget bounds total
/// SIZE but not DEPTH: a left-leaning operator spine (`x + 0 + 0 + … + 0`) is one
/// node wide per level yet arbitrarily deep, and the recursive walkers descend it
/// frame-for-frame — so a deep spine would overflow the native stack (an uncatchable
/// abort) before the node budget, which only trips at the bottom of the descent,
/// could fire. This caps walker recursion so a pathological spine is a clean typed
/// error, never a crash.
///
/// The value (96) stays below [`adapter`](crate::adapter)'s `SUBST_DEPTH_BUDGET`, chosen
/// there for the identical reason: these walkers carry non-trivial per-frame state
/// (a `HashMap` of substitutions, `Vec` accumulators), so a *few hundred* debug-build
/// frames already approach the default ~2 MiB worker-thread stack. 96 keeps the walk
/// comfortably within that budget on any stack the compiler might run on, while being
/// far deeper than any legitimate formula body or bound expression (a handful of
/// levels); anything deeper the evaluator's own `MAX_EVAL_DEPTH` would reject anyway.
const FORMULA_MAX_NODE_DEPTH: usize = 96;

/// Descend one AST level, failing with a clean [`LowerError::FormulaNestingTooDeep`]
/// the moment the walker would exceed [`FORMULA_MAX_NODE_DEPTH`] frames. Returns the
/// child depth to pass to the recursive call, so a walker reads
/// `walk(child, …, descend(node_depth)?)` at every recursion — the check happens
/// BEFORE the recursive call is made, so the stack never actually grows past the cap.
fn descend(node_depth: usize) -> Result<usize, LowerError> {
    if node_depth >= FORMULA_MAX_NODE_DEPTH {
        Err(LowerError::FormulaNestingTooDeep {
            limit: FORMULA_MAX_NODE_DEPTH,
        })
    } else {
        Ok(node_depth + 1)
    }
}

/// Charge one node against the expansion budget, failing with a clean
/// [`LowerError::FormulaExpansionTooLarge`] the moment the cap is exceeded. Called
/// on every node [`substitute_expr`] / [`charged_clone`] / [`expand_rec`]
/// materialise, so the `2ⁿ` tree is never fully built — the guard trips partway
/// through the first oversized clone and unwinds.
fn charge(budget: &mut usize) -> Result<(), LowerError> {
    *budget += 1;
    if *budget > FORMULA_MAX_EXPANSION_NODES {
        Err(LowerError::FormulaExpansionTooLarge {
            limit: FORMULA_MAX_EXPANSION_NODES,
        })
    } else {
        Ok(())
    }
}

/// Deep-clone `expr`, charging the expansion [`budget`](charge) for every node.
/// Used by [`substitute_expr`] when a parameter reference is replaced by its bound
/// argument subtree: a naive `.clone()` would copy an arbitrarily large subtree in
/// one unmetered step (the `g(x) = x * x` duplication vector), so cloning THROUGH
/// the budget is what makes the exponential bail early — the clone of the second
/// `x` trips the cap and unwinds before the doubled tree exists.
fn charged_clone(
    expr: &ExprAst,
    budget: &mut usize,
    node_depth: usize,
) -> Result<ExprAst, LowerError> {
    charge(budget)?;
    // Bound the descent as well as the size: a bound argument subtree can itself be
    // an arbitrarily deep operator spine, so cloning it must not recurse without a
    // frame cap (see [`FORMULA_MAX_NODE_DEPTH`]).
    let d = descend(node_depth)?;
    Ok(match expr {
        ExprAst::Ref(_) | ExprAst::Lit(_) | ExprAst::ExactLit(_) | ExprAst::Agg(_, _) => {
            expr.clone()
        }
        ExprAst::Bin(op, a, b) => ExprAst::Bin(
            *op,
            Box::new(charged_clone(a, budget, d)?),
            Box::new(charged_clone(b, budget, d)?),
        ),
        ExprAst::Compare(op, a, b) => ExprAst::Compare(
            *op,
            Box::new(charged_clone(a, budget, d)?),
            Box::new(charged_clone(b, budget, d)?),
        ),
        ExprAst::Call2(f, a, b) => ExprAst::Call2(
            *f,
            Box::new(charged_clone(a, budget, d)?),
            Box::new(charged_clone(b, budget, d)?),
        ),
        ExprAst::Abs(a) => ExprAst::Abs(Box::new(charged_clone(a, budget, d)?)),
        ExprAst::Floor(a) => ExprAst::Floor(Box::new(charged_clone(a, budget, d)?)),
        ExprAst::Ceil(a) => ExprAst::Ceil(Box::new(charged_clone(a, budget, d)?)),
        ExprAst::Round(a) => ExprAst::Round(Box::new(charged_clone(a, budget, d)?)),
        ExprAst::RoundTo(a, n) => ExprAst::RoundTo(Box::new(charged_clone(a, budget, d)?), *n),
        ExprAst::ToScientific(a, n) => {
            ExprAst::ToScientific(Box::new(charged_clone(a, budget, d)?), *n)
        }
        ExprAst::ToPercent(a, n) => ExprAst::ToPercent(Box::new(charged_clone(a, budget, d)?), *n),
        ExprAst::ToCurrency(a, code, n) => {
            ExprAst::ToCurrency(Box::new(charged_clone(a, budget, d)?), code.clone(), *n)
        }
        ExprAst::Trunc(a) => ExprAst::Trunc(Box::new(charged_clone(a, budget, d)?)),
        ExprAst::Sign(a) => ExprAst::Sign(Box::new(charged_clone(a, budget, d)?)),
        ExprAst::Call(f, a) => ExprAst::Call(*f, Box::new(charged_clone(a, budget, d)?)),
        ExprAst::Apply(name, args) => {
            let mut out = Vec::with_capacity(args.len());
            for a in args {
                out.push(charged_clone(a, budget, d)?);
            }
            ExprAst::Apply(name.clone(), out)
        }
    })
}

/// A `contributes … from <formula-app> <op> <thr>` clause held for the deferred
/// branch-on-formula pass (see [`lower`]). Its LHS formula must be computed after
/// every `observe` is in the KB, so the branch (declared in a library) and the
/// numbers (supplied by a consumer) can meet.
struct DeferredFormulaPredicate {
    /// The formula-application LHS (e.g. `bmi(body_mass, height)`).
    lhs: ExprAst,
    op: CmpOp,
    /// The threshold expression (`30`); may itself apply a formula.
    rhs: ExprAst,
    /// The saturating likelihood ratio (already `check_lr`-validated).
    lr: f64,
    /// The verdict this branch supports (`obese`), already lowered.
    conclusion: CoreTerm,
    /// The branch clause's OWN provenance (e.g. WHO's obesity threshold) — distinct
    /// from the applied formula's provenance, which rides on the derived slot.
    prov: Provenance,
}

/// Recursively expand every [`ExprAst::Apply`] in `expr` into the applied
/// formula's substituted body — the RS-1 composition core — returning the
/// fully-expanded, application-free [`ExprAst`] ready for [`lower_expr`], PLUS the
/// ordered provenance chain of every formula applied during expansion.
///
/// ## What "expand" means
///
/// `formula ratio(numerator, denominator) = quotient(numerator, denominator)`
/// applied as `ratio(a, b)` first substitutes `numerator → a`, `denominator → b`
/// to get `quotient(a, b)`; expanding THAT substitutes `quotient`'s own body
/// (`dividend / divisor`) to get `a / b`. Both formulas' provenances are collected
/// so the composed derivation cites each (see [`compose_provenance`]).
///
/// ## Totality — always halt or error, never hang
///
/// `depth` counts formula-body entries (not AST nodes): each time we descend into
/// a callee's substituted body we recurse at `depth + 1`, and once it reaches
/// [`FORMULA_MAX_APPLY_DEPTH`] a self/mutually-recursive formula returns a clean
/// [`LowerError::FormulaRecursionTooDeep`] instead of overflowing the stack. This
/// is the compute analogue of the resolver's recursion guard — the substrate is
/// total by construction.
fn expand_applies(
    expr: &ExprAst,
    formulas: &HashMap<&str, &FormulaDef>,
    kb: &KnowledgeBase,
    depth: usize,
    annotation_budget: &AnnotationBudget,
) -> Result<(ExprAst, Vec<Provenance>), LowerError> {
    let mut applications = Vec::new();
    let mut guards = Vec::new();
    expand_applies_traced(
        expr,
        formulas,
        kb,
        depth,
        &mut applications,
        &mut guards,
        annotation_budget,
    )
}

fn expand_applies_traced(
    expr: &ExprAst,
    formulas: &HashMap<&str, &FormulaDef>,
    kb: &KnowledgeBase,
    depth: usize,
    applications: &mut Vec<FormulaApplicationTrace>,
    guards: &mut Vec<FormulaGuardTrace>,
    annotation_budget: &AnnotationBudget,
) -> Result<(ExprAst, Vec<Provenance>), LowerError> {
    let mut chain = Vec::new();
    // One shared node budget for the WHOLE expansion. The depth guard bounds
    // recursion LEVELS; this bounds total expanded SIZE, so a body that reuses a
    // parameter (`x * x`) composed n deep cannot balloon to 2^n nodes — the cap
    // trips first, in O(cap) time, with a clean `FormulaExpansionTooLarge`.
    // The names of the formulas currently OPEN on the expansion path (a stack). A
    // formula that names itself — directly (`loop(x) = loop(x)`) or through a cycle
    // (`a = b`, `b = a`) — reappears on this path at the moment it re-enters, so we
    // reject it in O(1) at recursion depth 1 rather than letting `expand_rec` nest
    // hundreds of frames deep and overflow the stack before the numeric depth guard
    // trips. This is path-scoped: a formula legitimately applied twice in SIBLING
    // positions (`f(x) = g(x) + g(x)`) is popped off the path between the two uses,
    // so reuse is never mistaken for recursion.
    let context = FormulaExpansionContext {
        formulas,
        kb,
        annotation_budget,
    };
    let mut state = FormulaExpansionState {
        chain: &mut chain,
        applications,
        guards,
        active: Vec::new(),
        budget: 0,
    };
    let expanded = expand_rec(expr, &context, depth, &mut state, 0)?;
    Ok((expanded, chain))
}

struct FormulaExpansionContext<'context, 'formula> {
    formulas: &'context HashMap<&'formula str, &'formula FormulaDef>,
    kb: &'context KnowledgeBase,
    annotation_budget: &'context AnnotationBudget,
}

struct FormulaExpansionState<'state> {
    chain: &'state mut Vec<Provenance>,
    applications: &'state mut Vec<FormulaApplicationTrace>,
    guards: &'state mut Vec<FormulaGuardTrace>,
    active: Vec<String>,
    budget: usize,
}

/// The recursive worker for [`expand_applies`]. Walks the expression; at an
/// [`ExprAst::Apply`] it resolves the callee, checks arity, expands the arguments
/// (siblings, same depth), records the callee's provenance, substitutes into the
/// callee body, and expands THAT body at `depth + 1`. Every other node is rebuilt
/// with its children expanded at the same depth.
#[inline(never)]
fn expand_rec(
    expr: &ExprAst,
    context: &FormulaExpansionContext<'_, '_>,
    depth: usize,
    state: &mut FormulaExpansionState<'_>,
    node_depth: usize,
) -> Result<ExprAst, LowerError> {
    // Charge one node for every node we visit/emit. This is the SIZE guard: the
    // shared budget is threaded through the entire recursion, so an exponentially
    // branching composition (`pₙ(x) = pₙ₋₁(x) * pₙ₋₁(x)`) trips the cap after
    // `FORMULA_MAX_EXPANSION_NODES` visits — in O(cap) time — instead of building
    // a 2ⁿ tree. The depth guard alone cannot bound this (depth grows linearly
    // while size grows exponentially).
    charge(&mut state.budget)?;
    // The DEPTH guard, orthogonal to both the size budget and the formula-apply
    // depth: this walker descends one native stack frame per AST level, so a deep
    // operator spine (`x + 0 + 0 + …`) — small in size, huge in depth — would
    // overflow the stack (an uncatchable abort) if only the size budget bounded it,
    // because that budget trips only at the BOTTOM of the descent. `d` is the depth
    // to pass to every child recursion; `descend` errors cleanly the moment the walk
    // would exceed `FORMULA_MAX_NODE_DEPTH` frames (see there).
    let d = descend(node_depth)?;
    match expr {
        ExprAst::Apply(name, args) => {
            // NUM-6a/6b built-ins: `round_to(x, n)` (n decimal PLACES) and
            // `round_sig(x, n)` (n significant FIGURES) — the precision narrowings.
            // Recognised by NAME here, BEFORE the user-formula lookup, so they need no
            // formula definition; they reuse the same comma-list application grammar as
            // user formulas (`quotient(a, b)`), which is why no new grammar or LaTeX
            // surface is required (ADJ-NUMERIC-SUBSTRATE §4.1). The value arg `x` is
            // expanded (it may itself be an application); the precision `n` must be an
            // INTEGER literal within the DoS cap [`MAX_ROUND_PLACES`] — non-negative for
            // `round_to`, and ≥ 1 for `round_sig` (zero significant figures is
            // meaningless). A variable, fraction, out-of-range, or oversized `n` is a
            // clean compile error, never a silent mis-rounding.
            if name == "round_to" || name == "round_sig" {
                if args.len() != 2 {
                    return Err(LowerError::FormulaArity {
                        formula: name.clone(),
                        expected: 2,
                        got: args.len(),
                    });
                }
                let min = if name == "round_sig" { 1.0 } else { 0.0 };
                let n = bounded_precision_literal(&args[1], min).ok_or_else(|| {
                    LowerError::FormulaBadArgument {
                        formula: name.clone(),
                    }
                })?;
                let spec = if name == "round_sig" {
                    logic_engine::RoundSpec::SigFigures(n)
                } else {
                    logic_engine::RoundSpec::Places(n)
                };
                let value = expand_rec(&args[0], context, depth, state, d)?;
                return Ok(ExprAst::RoundTo(Box::new(value), spec));
            }
            // FL-9 built-in: `floor(x)` — the greatest integer <= x. Recognised by NAME
            // here, before the user-formula lookup, on the same comma-list application
            // grammar. Maps directly onto the EXISTING `ExprAst::Floor` node — the same
            // one the `latex "…"` frontend already reaches for `\lfloor x\rfloor` — so
            // this is a new surface path to old machinery, not a new node. Exactly one
            // argument; the wrong count is a clean compile error.
            if name == "floor" {
                if args.len() != 1 {
                    return Err(LowerError::FormulaArity {
                        formula: name.clone(),
                        expected: 1,
                        got: args.len(),
                    });
                }
                let value = expand_rec(&args[0], context, depth, state, d)?;
                return Ok(ExprAst::Floor(Box::new(value)));
            }
            // FL-9/FL-11 built-ins: `mod(a, b)`, `max(a, b)`, `min(a, b)` — all three take
            // exactly two arguments and expand identically (expand both, wrap in the
            // built-in's own binary node), so they share ONE `if` block and one pair of
            // `a`/`b` locals rather than three near-duplicate blocks. This isn't just
            // tidiness: `expand_rec` recurses one native stack frame per AST level (see
            // [`FORMULA_MAX_NODE_DEPTH`]'s doc comment on how tight that margin already
            // is), and three separate blocks would each contribute their own `a`/`b`
            // bindings to this function's debug-build stack frame — measured to trip a
            // macOS CI runner's default ~2 MiB worker-thread stack a few AST levels short
            // of the depth guard on `deep_operator_spine_trips_the_nesting_guard_not_the_
            // stack`. Sharing the locals keeps this function's frame the same size adding
            // `max`/`min` as it was with `mod` alone.
            // `mod` maps onto the EXISTING `ExprAst::Bin(ArithOp::Mod, …)` node; `max`/`min`
            // onto the EXISTING `ExprAst::Call2(BinFn::Max/Min, …)` node — the same nodes
            // the `latex "…"` frontend already reaches for `a \bmod b`/`\max(a, b)`/
            // `\min(a, b)`. The plain grammar's `agg` production already claims the
            // ONE-argument shape of `max`/`min` (`max(slot)`, largest observed value of a
            // slot); this only ever fires for the two-argument shape `agg` cannot produce,
            // so there is no ambiguity to resolve.
            if name == "mod" || name == "max" || name == "min" {
                if args.len() != 2 {
                    return Err(LowerError::FormulaArity {
                        formula: name.clone(),
                        expected: 2,
                        got: args.len(),
                    });
                }
                let a = expand_rec(&args[0], context, depth, state, d)?;
                let b = expand_rec(&args[1], context, depth, state, d)?;
                return Ok(match name.as_str() {
                    "mod" => ExprAst::Bin(ArithOp::Mod, Box::new(a), Box::new(b)),
                    "max" => ExprAst::Call2(BinFn::Max, Box::new(a), Box::new(b)),
                    _ => ExprAst::Call2(BinFn::Min, Box::new(a), Box::new(b)),
                });
            }
            // NUM-6c built-in: `to_scientific(x [, figures])` — the scientific-notation
            // rendering. Recognised by NAME here, before the user-formula lookup, on the
            // same comma-list application grammar. `figures` is OPTIONAL: `to_scientific(x)`
            // uses the default mantissa precision [`DEFAULT_SCI_FIGURES`]; a stated
            // `to_scientific(x, n)` requires `n` a positive integer literal (`≥ 1`, since a
            // scientific mantissa has at least one significant figure) within the precision
            // cap [`MAX_ROUND_PLACES`]. A non-integer, zero, negative, oversized, or
            // non-literal `n`, or the wrong number of arguments, is a clean compile error.
            if name == "to_scientific" {
                if args.is_empty() || args.len() > 2 {
                    return Err(LowerError::FormulaArity {
                        formula: name.clone(),
                        expected: 2,
                        got: args.len(),
                    });
                }
                let figures = if args.len() == 2 {
                    bounded_precision_literal(&args[1], 1.0).ok_or_else(|| {
                        LowerError::FormulaBadArgument {
                            formula: name.clone(),
                        }
                    })?
                } else {
                    DEFAULT_SCI_FIGURES
                };
                let value = expand_rec(&args[0], context, depth, state, d)?;
                return Ok(ExprAst::ToScientific(Box::new(value), figures));
            }
            // NUM-6c built-in: `to_percent(x [, places])` — the percentage rendering.
            // Recognised by NAME here, before the user-formula lookup, on the same
            // comma-list application grammar. `places` is OPTIONAL: `to_percent(x)` uses
            // the default [`DEFAULT_PERCENT_PLACES`]; a stated `to_percent(x, n)` requires
            // `n` a NON-NEGATIVE integer literal (`≥ 0` — zero places is meaningful,
            // `"50%"`) within the precision cap [`MAX_ROUND_PLACES`]. A non-integer,
            // negative, oversized, or non-literal `n`, or the wrong argument count, is a
            // clean compile error.
            if name == "to_percent" {
                if args.is_empty() || args.len() > 2 {
                    return Err(LowerError::FormulaArity {
                        formula: name.clone(),
                        expected: 2,
                        got: args.len(),
                    });
                }
                let places = if args.len() == 2 {
                    bounded_precision_literal(&args[1], 0.0).ok_or_else(|| {
                        LowerError::FormulaBadArgument {
                            formula: name.clone(),
                        }
                    })?
                } else {
                    DEFAULT_PERCENT_PLACES
                };
                let value = expand_rec(&args[0], context, depth, state, d)?;
                return Ok(ExprAst::ToPercent(Box::new(value), places));
            }
            // NUM-6c built-in: `to_currency(x, code [, places])` — the money rendering.
            // Recognised by NAME here, before the user-formula lookup. The SECOND argument
            // is the currency CODE — a bare identifier (`USD`) taken verbatim: it parses as
            // an `ExprAst::Ref` and is NOT resolved as a slot (we read its name directly and
            // never expand it). `places` is OPTIONAL (3rd arg): default [`DEFAULT_CURRENCY_PLACES`];
            // a stated count must be a NON-NEGATIVE integer literal (`≥ 0` — `to_currency(x,
            // JPY, 0)`) within the precision cap [`MAX_ROUND_PLACES`]. A missing/non-identifier
            // code, a non-integer/negative/oversized/non-literal `places`, or the wrong argument
            // count is a clean compile error.
            if name == "to_currency" {
                if args.len() < 2 || args.len() > 3 {
                    return Err(LowerError::FormulaArity {
                        formula: name.clone(),
                        expected: 3,
                        got: args.len(),
                    });
                }
                // The code is a bare identifier (an un-expanded `Ref`); anything else is a
                // bad argument (a number, a formula application, an already-substituted value).
                // Identifiers lex lowercase (`usd`), but currency codes are canonically the
                // uppercase ISO-4217 form, so we normalize to uppercase for the rendered
                // `CODE d.dd` string and the audit record — `usd` → `USD 33.33`.
                let code = match &args[1] {
                    ExprAst::Ref(c) if !c.is_empty() => c.to_uppercase(),
                    _ => {
                        return Err(LowerError::FormulaBadArgument {
                            formula: name.clone(),
                        })
                    }
                };
                let places = if args.len() == 3 {
                    bounded_precision_literal(&args[2], 0.0).ok_or_else(|| {
                        LowerError::FormulaBadArgument {
                            formula: name.clone(),
                        }
                    })?
                } else {
                    DEFAULT_CURRENCY_PLACES
                };
                let value = expand_rec(&args[0], context, depth, state, d)?;
                return Ok(ExprAst::ToCurrency(Box::new(value), code, places));
            }
            // Resolve the callee against the SAME registry the top-level query path
            // uses. An unknown name is a clean, specific error — distinct from an
            // aggregation or built-in call, which never reach here (they are separate
            // AST nodes recognised earlier in the grammar).
            let fd = *context
                .formulas
                .get(name.as_str())
                .ok_or_else(|| LowerError::FormulaUnknown { name: name.clone() })?;
            if fd.params.len() != args.len() {
                return Err(LowerError::FormulaArity {
                    formula: name.clone(),
                    expected: fd.params.len(),
                    got: args.len(),
                });
            }
            // Expand the ARGUMENTS first — an argument may itself be an application
            // (`ratio(product(a, b), c)`). They are siblings of this call, so they
            // expand at the SAME depth (they are not a deeper formula body).
            let mut subst: HashMap<String, ExprAst> = HashMap::new();
            for (param, arg) in fd.params.iter().zip(args.iter()) {
                subst.insert(param.clone(), expand_rec(arg, context, depth, state, d)?);
            }
            let provenance = annotations_to_provenance(&fd.annotations, context.annotation_budget)?;
            state.applications.push(FormulaApplicationTrace {
                formula: fd.name.clone(),
                provenance: provenance.clone(),
            });
            enforce_preconditions(
                fd,
                &subst,
                context.kb,
                state.applications,
                state.guards,
                context.formulas,
                context.annotation_budget,
            )?;
            // The cycle guard: if this formula is already OPEN on the expansion path,
            // re-entering it is (directly or mutually) recursive. ADJ formulas have
            // no base case, so a cycle can only diverge — reject it here, in O(1), at
            // the moment of re-entry, so we never nest deep enough to overflow the
            // stack.
            if state.active.iter().any(|n| n == name) {
                return Err(LowerError::FormulaRecursionTooDeep {
                    formula: name.clone(),
                    limit: FORMULA_MAX_APPLY_DEPTH,
                });
            }
            // The depth guard: a belt-and-suspenders bound on a legitimately deep (but
            // acyclic) composition. Entering the callee's body is one level deeper.
            if depth + 1 >= FORMULA_MAX_APPLY_DEPTH {
                return Err(LowerError::FormulaRecursionTooDeep {
                    formula: name.clone(),
                    limit: FORMULA_MAX_APPLY_DEPTH,
                });
            }
            // Record this formula's provenance in the composition chain (outer
            // formulas appear before the inner formulas they call).
            state.chain.push(provenance);
            // Bind params → expanded args, substitute into the callee body (charged
            // against the same budget), and expand that body in turn
            // (formula-calls-formula) at depth + 1. The callee is pushed onto the
            // active path for the duration of its body expansion and popped after, so
            // a later SIBLING application of the same formula is not seen as a cycle.
            // Fold the callee's `let`-steps (RS-2) into its effective body FIRST
            // so a multi-step callee composes correctly when called from another
            // formula, then substitute the caller's args into it.
            let callee_body = effective_body(fd, &mut state.budget, d)?;
            let substituted = substitute_expr(&callee_body, &subst, &mut state.budget, d)?;
            state.active.push(name.clone());
            let expanded = expand_rec(&substituted, context, depth + 1, state, d);
            state.active.pop();
            expanded
        }
        // Leaves carry no application.
        ExprAst::Ref(_) | ExprAst::Lit(_) | ExprAst::ExactLit(_) | ExprAst::Agg(_, _) => {
            Ok(expr.clone())
        }
        // Binary nodes: expand both operands at the same depth.
        ExprAst::Bin(op, a, b) => Ok(ExprAst::Bin(
            *op,
            Box::new(expand_rec(a, context, depth, state, d)?),
            Box::new(expand_rec(b, context, depth, state, d)?),
        )),
        ExprAst::Compare(op, a, b) => Ok(ExprAst::Compare(
            *op,
            Box::new(expand_rec(a, context, depth, state, d)?),
            Box::new(expand_rec(b, context, depth, state, d)?),
        )),
        ExprAst::Call2(f, a, b) => Ok(ExprAst::Call2(
            *f,
            Box::new(expand_rec(a, context, depth, state, d)?),
            Box::new(expand_rec(b, context, depth, state, d)?),
        )),
        // Unary nodes: expand the single operand.
        ExprAst::Abs(a) => Ok(ExprAst::Abs(Box::new(expand_rec(
            a, context, depth, state, d,
        )?))),
        ExprAst::Floor(a) => Ok(ExprAst::Floor(Box::new(expand_rec(
            a, context, depth, state, d,
        )?))),
        ExprAst::Ceil(a) => Ok(ExprAst::Ceil(Box::new(expand_rec(
            a, context, depth, state, d,
        )?))),
        ExprAst::Round(a) => Ok(ExprAst::Round(Box::new(expand_rec(
            a, context, depth, state, d,
        )?))),
        ExprAst::RoundTo(a, n) => Ok(ExprAst::RoundTo(
            Box::new(expand_rec(a, context, depth, state, d)?),
            *n,
        )),
        ExprAst::ToScientific(a, n) => Ok(ExprAst::ToScientific(
            Box::new(expand_rec(a, context, depth, state, d)?),
            *n,
        )),
        ExprAst::ToPercent(a, n) => Ok(ExprAst::ToPercent(
            Box::new(expand_rec(a, context, depth, state, d)?),
            *n,
        )),
        ExprAst::ToCurrency(a, code, n) => Ok(ExprAst::ToCurrency(
            Box::new(expand_rec(a, context, depth, state, d)?),
            code.clone(),
            *n,
        )),
        ExprAst::Trunc(a) => Ok(ExprAst::Trunc(Box::new(expand_rec(
            a, context, depth, state, d,
        )?))),
        ExprAst::Sign(a) => Ok(ExprAst::Sign(Box::new(expand_rec(
            a, context, depth, state, d,
        )?))),
        ExprAst::Call(f, a) => Ok(ExprAst::Call(
            *f,
            Box::new(expand_rec(a, context, depth, state, d)?),
        )),
    }
}

/// Compose a derived value's provenance from a `primary` envelope plus the chain
/// of formulas applied to produce it (RS-1). The primary is the outer claim's own
/// cite (e.g. `ratio`'s definition); each applied formula's primary span becomes a
/// **corroborating** [`Citation`] (documentary only — it carries no LR weight, it
/// just lets the audit trail list every formula that participated). So a value
/// computed as `ratio` *via* `quotient` renders BOTH citations.
fn compose_provenance(mut primary: Provenance, chain: &[Provenance]) -> Provenance {
    for p in chain {
        if !p.source.trim().is_empty() {
            primary.corroborations.push(Citation::new(
                p.source.clone(),
                p.locator.clone().unwrap_or_default(),
            ));
        }
        // Preserve any corroborations the applied formula itself carried.
        for c in &p.corroborations {
            primary.corroborations.push(c.clone());
        }
    }
    primary
}

/// Compose provenance for a derivation that has NO claim of its own (a `let`, or a
/// branch-on-formula derived slot) but applied one or more formulas. The first
/// applied formula is the primary; the rest corroborate. Returns `None` when the
/// chain is empty (a plain `let` over observed slots — no library claim to cite).
fn compose_chain(chain: &[Provenance]) -> Option<Provenance> {
    let (first, rest) = chain.split_first()?;
    Some(compose_provenance(first.clone(), rest))
}

/// If the query `goal` is a FORMULA APPLICATION — its functor names a registered
/// formula and its argument count matches that formula's parameter count —
/// return the matching definition. A ground atom, a `$variable` goal, or an
/// arity mismatch returns `None` (it is an ordinary query, not an application).
fn formula_for_query<'a>(
    goal: &AstTerm,
    formulas: &HashMap<&str, &'a FormulaDef>,
) -> Result<Option<&'a FormulaDef>, LowerError> {
    if let AstTerm::Compound { functor, args } = goal {
        if let Some(fd) = formulas.get(functor.as_str()) {
            if fd.params.len() != args.len() {
                return Err(LowerError::FormulaArity {
                    formula: functor.clone(),
                    expected: fd.params.len(),
                    got: args.len(),
                });
            }
            return Ok(Some(fd));
        }
    }
    Ok(None)
}

/// APPLY a formula: bind each parameter to the correspondingly-positioned
/// argument and substitute into the formula body, yielding a parameter-free
/// [`ExprAst`] ready for the existing [`lower_expr`]/`compute` path. An argument
/// that is a plain identifier binds the parameter to a like-named slot
/// (`ExprAst::Ref`); a number literal binds it to that constant (`ExprAst::Lit`).
/// Any other argument shape is a [`LowerError::FormulaBadArgument`].
fn apply_formula(
    fd: &FormulaDef,
    goal: &AstTerm,
    kb: &KnowledgeBase,
    applications: &[FormulaApplicationTrace],
    guards: &mut Vec<FormulaGuardTrace>,
    formulas: &HashMap<&str, &FormulaDef>,
    annotation_budget: &AnnotationBudget,
) -> Result<ExprAst, LowerError> {
    let args: &[AstTerm] = match goal {
        AstTerm::Compound { args, .. } => args,
        _ => &[],
    };
    let mut subst: HashMap<String, ExprAst> = HashMap::new();
    for (param, arg) in fd.params.iter().zip(args.iter()) {
        let bound = match arg {
            AstTerm::Atom(name) => ExprAst::Ref(name.clone()),
            // Preserve a numeric argument through guard validation. The compute
            // layer still consumes `f64`, so guarded calls reject a value-changing
            // conversion before evaluation.
            AstTerm::Num(x) => ExprAst::ExactLit(x.clone()),
            _ => {
                return Err(LowerError::FormulaBadArgument {
                    formula: fd.name.clone(),
                })
            }
        };
        subst.insert(param.clone(), bound);
    }
    enforce_preconditions(
        fd,
        &subst,
        kb,
        applications,
        guards,
        formulas,
        annotation_budget,
    )?;
    // A shallow, one-level substitution of leaf bindings (a query's args are atoms
    // or numbers) — its own local budget guards a body that reuses a parameter; the
    // deeper formula-calls-formula expansion of the resulting body runs later, in
    // `expand_applies`, under that call's own shared budget. The `let`-steps
    // (RS-2) are folded into a single effective body FIRST (so the param
    // substitution below reaches into the inlined steps), then param-substituted.
    let mut budget: usize = 0;
    let effective = effective_body(fd, &mut budget, 0)?;
    substitute_expr(&effective, &subst, &mut budget, 0)
}

/// The `symbolic` analogue of [`formula_for_query`]: is this query's goal an
/// APPLICATION of a declared `symbolic … for <var>` clause? Note the arity
/// check is against `sd.params` — the solve-for target is never itself an
/// argument (rung-0 solves FOR it, the caller never supplies it).
fn symbolic_for_query<'a>(
    goal: &AstTerm,
    symbolics: &HashMap<&str, &'a SymbolicDef>,
) -> Result<Option<&'a SymbolicDef>, LowerError> {
    if let AstTerm::Compound { functor, args } = goal {
        if let Some(sd) = symbolics.get(functor.as_str()) {
            if sd.params.len() != args.len() {
                return Err(LowerError::SymbolicArity {
                    symbolic: functor.clone(),
                    expected: sd.params.len(),
                    got: args.len(),
                });
            }
            return Ok(Some(sd));
        }
    }
    Ok(None)
}

/// APPLY-AND-SOLVE a `symbolic … for <var>` clause (ADJ-FORMULA-LIBRARIES FL-10
/// §3D, rung-0 of the CAS-wiring rung): bind every declared parameter to its
/// query argument exactly like [`apply_formula`] (same `Atom → Ref` / `Num →
/// ExactLit` binding, no preconditions to enforce — rung-0 has none), then
/// solve `lhs == rhs` for `solve_for` and hand back the answer as a bare
/// numeric [`ExprAst`] leaf, ready for the SAME `lower_expr`/`compute` path a
/// `formula` application uses.
///
/// The solve itself goes through the SAME `Backend`/`VM` seam every CAS
/// dialect in this workspace uses (`crate::symbolic_backend::RungZeroBackend`,
/// mirroring `macsyma-runtime`'s `MacsymaBackend`/`solve_handler` — the one
/// existing example): the equation is translated to a `symbolic_ir::IRNode`,
/// wrapped in `Solve(equation, target)`, and evaluated through
/// `symbolic_vm::VM::eval`, which dispatches to a handler that calls
/// `cas_solve::solve_linear_system`. Closes the gap the rest of `adj-lang` had
/// left: `symbolic-vm`/`cas-solve` existed in the workspace but nothing in the
/// surface language ever called into them.
fn apply_symbolic(
    sd: &SymbolicDef,
    goal: &AstTerm,
    kb: &KnowledgeBase,
    formulas: &HashMap<&str, &FormulaDef>,
) -> Result<ExprAst, LowerError> {
    // §3D step 1: the target is the UNKNOWN this equation solves for — it may
    // not also be independently bound, or "solve for R" and "R is already 4"
    // could silently disagree with no error raised.
    if kb.observed_value(&sd.solve_for).is_some() || kb.derived_for(&sd.solve_for).is_some() {
        return Err(LowerError::SymbolicTargetAlreadyBound {
            symbolic: sd.name.clone(),
            variable: sd.solve_for.clone(),
        });
    }
    let args: &[AstTerm] = match goal {
        AstTerm::Compound { args, .. } => args,
        _ => &[],
    };
    let mut subst: HashMap<String, ExprAst> = HashMap::new();
    for (param, arg) in sd.params.iter().zip(args.iter()) {
        let bound = match arg {
            AstTerm::Atom(name) => ExprAst::Ref(name.clone()),
            AstTerm::Num(x) => ExprAst::ExactLit(x.clone()),
            _ => {
                return Err(LowerError::SymbolicBadArgument {
                    symbolic: sd.name.clone(),
                })
            }
        };
        subst.insert(param.clone(), bound);
    }
    let mut budget: usize = 0;
    let lhs = substitute_expr(&sd.lhs, &subst, &mut budget, 0)?;
    let rhs = substitute_expr(&sd.rhs, &subst, &mut budget, 0)?;
    let lhs_ir = expr_to_irnode(&lhs, &sd.solve_for, kb, formulas, &sd.name)?;
    let rhs_ir = expr_to_irnode(&rhs, &sd.solve_for, kb, formulas, &sd.name)?;
    let equation_ir = symbolic_ir::apply(symbolic_ir::sym(symbolic_ir::EQUAL), vec![lhs_ir, rhs_ir]);
    let solve_call = symbolic_ir::apply(
        symbolic_ir::sym(cas_solve::SOLVE),
        vec![equation_ir, symbolic_ir::sym(sd.solve_for.clone())],
    );
    let mut vm = symbolic_vm::VM::new(Box::new(crate::symbolic_backend::RungZeroBackend::new()));
    match vm.eval(solve_call) {
        // A successful solve returns `Rule(target, value)` (see
        // `RungZeroBackend::solve_handler`); anything else (including the
        // unevaluated `Solve(...)` fallback the handler returns on a singular
        // or non-linear system) means the system had no unique solution.
        symbolic_ir::IRNode::Apply(node)
            if matches!(&node.head, symbolic_ir::IRNode::Symbol(s) if s == symbolic_ir::RULE)
                && node.args.len() == 2 =>
        {
            match &node.args[1] {
                symbolic_ir::IRNode::Integer(n) => Ok(ExprAst::ExactLit(NumLit::Int(*n))),
                symbolic_ir::IRNode::Rational(n, d) => Ok(ExprAst::Bin(
                    ArithOp::Div,
                    Box::new(ExprAst::ExactLit(NumLit::Int(*n))),
                    Box::new(ExprAst::ExactLit(NumLit::Int(*d))),
                )),
                _ => Err(LowerError::SymbolicUnsupportedSolutionShape {
                    symbolic: sd.name.clone(),
                }),
            }
        }
        _ => Err(LowerError::SymbolicUnsolvable {
            symbolic: sd.name.clone(),
        }),
    }
}

/// Narrow an [`ExactRational`] (arbitrary-precision) to a [`symbolic_ir::IRNode`]
/// constant (`Integer` or `Rational`) — the boundary between adj-lang's own
/// KB-scale exactness and the CAS IR. The established i64-extraction idiom
/// (`adj-constraint-solver`'s numerator/denominator round-trip, via
/// [`cas_solve::frac::Frac`]); `None` on overflow, never silently truncated —
/// including the `i64::MIN` boundary specifically, which `parse::<i64>()`
/// accepts but neither `Frac::new` nor `symbolic_ir::rat` can safely carry
/// (both negate a negative denominator with plain `i64` arithmetic, and
/// `-i64::MIN` itself overflows `i64`).
fn checked_i64(value: &bignum_core::BigInteger) -> Option<i64> {
    let n: i64 = value.to_string().parse().ok()?;
    if n == i64::MIN {
        return None;
    }
    Some(n)
}

fn exact_rational_to_irnode(value: &ExactRational) -> Option<symbolic_ir::IRNode> {
    let numer = checked_i64(value.numerator())?;
    let denom = checked_i64(value.denominator())?;
    Some(cas_solve::frac::Frac::new(numer, denom).to_irnode())
}

/// Translate a `symbolic` equation side to a [`symbolic_ir::IRNode`] — a
/// small, rung-0-scoped structural mirror, restricted to `+ − × ÷`, of what
/// `cas-solve`'s own `solve_linear_system` accepts (`Add`/`Sub`/`Mul` over a
/// `Symbol` target and numeric constants — see `linear_system.rs`'s
/// `linear_eval`, which has no `Div` case).
///
/// Any sub-expression that does not mention `target` at all is short-circuited
/// straight to [`eval_closed`], through the SAME `lower_expr`/`compute` path
/// every other expression in `adj-lang` evaluates through — this is what lets
/// a bound parameter reach the KB (`Ref("current")` resolves to its observed
/// value) AND, as a side effect, lets a bound side use ANY expression
/// `compute` supports (`floor`, `sqrt`, even a composed `formula`), not just
/// `+ − × ÷` — only the TARGET-carrying side of the equation is restricted to
/// linear shape. A target-carrying `Div` is legal too: since the divisor must
/// be target-free (dividing by the unknown is nonlinear), it is folded to a
/// constant and re-expressed as a `Mul` by its reciprocal, which
/// `solve_linear_system` DOES understand.
fn expr_to_irnode(
    expr: &ExprAst,
    target: &str,
    kb: &KnowledgeBase,
    formulas: &HashMap<&str, &FormulaDef>,
    symbolic_name: &str,
) -> Result<symbolic_ir::IRNode, LowerError> {
    let overflow = || LowerError::SymbolicCoefficientOverflow {
        symbolic: symbolic_name.to_string(),
    };
    let nonlinear = || LowerError::SymbolicNonLinear {
        symbolic: symbolic_name.to_string(),
    };
    if !contains_ref(expr, target) {
        let v = eval_closed(expr, kb, formulas, symbolic_name)?;
        return exact_rational_to_irnode(&v).ok_or_else(overflow);
    }
    match expr {
        ExprAst::Ref(name) if name == target => Ok(symbolic_ir::sym(target)),
        ExprAst::Bin(op @ (ArithOp::Add | ArithOp::Sub), a, b) => {
            let head = if *op == ArithOp::Add {
                symbolic_ir::ADD
            } else {
                symbolic_ir::SUB
            };
            let a_ir = expr_to_irnode(a, target, kb, formulas, symbolic_name)?;
            let b_ir = expr_to_irnode(b, target, kb, formulas, symbolic_name)?;
            Ok(symbolic_ir::apply(symbolic_ir::sym(head), vec![a_ir, b_ir]))
        }
        ExprAst::Bin(ArithOp::Mul, a, b) => {
            let a_has = contains_ref(a, target);
            let b_has = contains_ref(b, target);
            if a_has && b_has {
                return Err(nonlinear());
            }
            let a_ir = expr_to_irnode(a, target, kb, formulas, symbolic_name)?;
            let b_ir = expr_to_irnode(b, target, kb, formulas, symbolic_name)?;
            Ok(symbolic_ir::apply(
                symbolic_ir::sym(symbolic_ir::MUL),
                vec![a_ir, b_ir],
            ))
        }
        ExprAst::Bin(ArithOp::Div, a, b) => {
            if contains_ref(b, target) {
                return Err(nonlinear());
            }
            let divisor = eval_closed(b, kb, formulas, symbolic_name)?;
            if divisor == ExactRational::from_i128(0) {
                return Err(LowerError::ComputationFailed {
                    name: symbolic_name.to_string(),
                    detail: "division by zero while translating the equation to CAS IR"
                        .to_string(),
                });
            }
            // a / b  ⇒  a * (1/b) — `solve_linear_system`'s linear extraction
            // has no `Div` case, only `Mul` by a constant factor.
            let reciprocal_ir = symbolic_ir::rat(
                checked_i64(divisor.denominator()).ok_or_else(overflow)?,
                checked_i64(divisor.numerator()).ok_or_else(overflow)?,
            );
            let a_ir = expr_to_irnode(a, target, kb, formulas, symbolic_name)?;
            Ok(symbolic_ir::apply(
                symbolic_ir::sym(symbolic_ir::MUL),
                vec![a_ir, reciprocal_ir],
            ))
        }
        // Every other node shape (Pow/Mod, transcendental calls, Abs/Floor/…,
        // Apply) is rejected the moment `target` participates in it — `contains_ref`
        // already ruled out the "doesn't mention target, fold it closed" escape
        // above, so reaching here means the target sits inside a shape rung-0's
        // translator does not linearize.
        _ => Err(nonlinear()),
    }
}

/// `true` iff `expr` contains a [`ExprAst::Ref`] naming `target` anywhere in its
/// tree. Used by [`linear_coeffs`] to decide whether a sub-expression can be
/// folded to a plain number via [`eval_closed`] or must be linearized further.
fn contains_ref(expr: &ExprAst, target: &str) -> bool {
    let mut refs = Vec::new();
    collect_refs(expr, &mut refs);
    refs.iter().any(|r| r == target)
}

/// Evaluate a `target`-free sub-expression to a single [`ExactRational`],
/// through the SAME `lower_expr`/`compute` path every other expression in
/// `adj-lang` evaluates through — so a bound side of a `symbolic` equation can
/// be anything `compute` supports (a KB slot, a `floor`, a nested `formula`
/// application), not a hand-rolled arithmetic subset.
fn eval_closed(
    expr: &ExprAst,
    kb: &KnowledgeBase,
    formulas: &HashMap<&str, &FormulaDef>,
    symbolic_name: &str,
) -> Result<ExactRational, LowerError> {
    let cexpr = lower_expr(expr, formulas)?;
    let derived = compute("__symbolic_coefficient", &cexpr, kb).map_err(|e| {
        LowerError::ComputationFailed {
            name: symbolic_name.to_string(),
            detail: format!("{e:?}"),
        }
    })?;
    derived.exact.ok_or_else(|| LowerError::SymbolicNotExact {
        symbolic: symbolic_name.to_string(),
    })
}

/// Evaluate a formula's declared requirements against its bound arguments before
/// materializing the body. A false or unresolved requirement is carried upward
/// as structured abstention control flow; malformed requirements were already
/// rejected by [`validate_formula`].
#[inline(never)]
fn enforce_preconditions(
    fd: &FormulaDef,
    subst: &HashMap<String, ExprAst>,
    kb: &KnowledgeBase,
    applications: &[FormulaApplicationTrace],
    guards: &mut Vec<FormulaGuardTrace>,
    formulas: &HashMap<&str, &FormulaDef>,
    annotation_budget: &AnnotationBudget,
) -> Result<(), LowerError> {
    for (
        precondition_index,
        FormulaPrecondition {
            predicate,
            arguments,
        },
    ) in fd.preconditions.iter().enumerate()
    {
        let provenance = annotations_to_provenance(&fd.annotations, annotation_budget)?;
        let parameter = match &arguments[0] {
            ExprAst::Ref(name) => Some(name.clone()),
            _ => None,
        };
        let mut budget = 0;
        let argument = substitute_expr(&arguments[0], subst, &mut budget, 0)?;
        let computed = match compute(
            format!("__precondition_{}_{}", fd.name, predicate),
            &lower_expr(&argument, formulas)?,
            kb,
        ) {
            Ok(value) => value,
            Err(error @ logic_engine::compute::ComputeError::UnknownSlot { .. })
            | Err(error @ logic_engine::compute::ComputeError::EmptyAggregation { .. }) => {
                let detail = format!("{error:?}");
                guards.push(FormulaGuardTrace {
                    formula: fd.name.clone(),
                    predicate: predicate.clone(),
                    precondition_index,
                    parameter: parameter.clone(),
                    outcome: FormulaGuardOutcome::Unresolved,
                    value: None,
                    exact: None,
                    precision_loss: false,
                    plan: None,
                    tree: None,
                    scope: None,
                    fact_ids: Vec::new(),
                    computation_ids: Vec::new(),
                    detail: Some(detail.clone()),
                    provenance: provenance.clone(),
                });
                return Err(LowerError::FormulaPreconditionAbstained {
                    abstention: Box::new(FormulaAbstention {
                        name: fd.name.clone(),
                        formula: fd.name.clone(),
                        predicate: predicate.clone(),
                        precondition_index,
                        parameter,
                        actual: None,
                        actual_exact: None,
                        detail: Some(detail),
                        fact_ids: Vec::new(),
                        computation_ids: Vec::new(),
                        provenance,
                        guards: guards.clone(),
                        formula_sequence: applications.to_vec(),
                    }),
                });
            }
            Err(error) => {
                return Err(LowerError::ComputationFailed {
                    name: format!("{} precondition {precondition_index}", fd.name),
                    detail: format!("{error:?}"),
                });
            }
        };
        if computed.precision_loss {
            return Err(LowerError::FormulaArgumentPrecisionLoss {
                formula: fd.name.clone(),
                parameter: parameter
                    .clone()
                    .unwrap_or_else(|| format!("precondition[{precondition_index}]")),
            });
        }
        let is_zero = computed
            .exact
            .as_ref()
            .map(|value| value.numerator().is_zero())
            .unwrap_or(computed.value == 0.0);
        let dependencies = precondition_dependencies(
            &computed.tree,
            computed.scope.fact_limit,
            computed.scope.derived_limit,
            kb,
        )
        .map_err(|detail| LowerError::ComputationFailed {
            name: format!("{} precondition {precondition_index}", fd.name),
            detail,
        })?;
        let failed = predicate == "nonzero" && is_zero;
        guards.push(FormulaGuardTrace {
            formula: fd.name.clone(),
            predicate: predicate.clone(),
            precondition_index,
            parameter: parameter.clone(),
            outcome: if failed {
                FormulaGuardOutcome::Failed
            } else {
                FormulaGuardOutcome::Passed
            },
            value: Some(computed.value),
            exact: computed.exact.clone(),
            precision_loss: computed.precision_loss,
            plan: Some(computed.expr.clone()),
            tree: Some(computed.tree.clone()),
            scope: Some(computed.scope),
            fact_ids: dependencies.fact_ids.clone(),
            computation_ids: dependencies.computation_ids.clone(),
            detail: None,
            provenance: provenance.clone(),
        });
        if failed {
            return Err(LowerError::FormulaPreconditionAbstained {
                abstention: Box::new(FormulaAbstention {
                    name: fd.name.clone(),
                    formula: fd.name.clone(),
                    predicate: predicate.clone(),
                    precondition_index,
                    parameter,
                    actual: Some(computed.value),
                    actual_exact: computed.exact,
                    detail: None,
                    fact_ids: dependencies.fact_ids,
                    computation_ids: dependencies.computation_ids,
                    provenance,
                    guards: guards.clone(),
                    formula_sequence: applications.to_vec(),
                }),
            });
        }
    }
    Ok(())
}

fn precondition_dependencies(
    tree: &logic_engine::compute::DerivationNode,
    fact_limit: u64,
    derived_limit: usize,
    kb: &KnowledgeBase,
) -> Result<FormulaGuardDependencies, String> {
    struct DependencyCollector<'a> {
        kb: &'a KnowledgeBase,
        visiting: HashSet<usize>,
        completed: HashSet<usize>,
        computation_ids: Vec<ComputationId>,
        fact_ids: Vec<FactId>,
    }

    impl DependencyCollector<'_> {
        fn collect_derived(&mut self, index: usize) -> Result<(), String> {
            if self.completed.contains(&index) {
                return Ok(());
            }
            if !self.visiting.insert(index) {
                return Err("cycle in precondition derived references".to_string());
            }
            let derived = self.kb.derived_bindings().get(index).ok_or_else(|| {
                format!("precondition derived index {index} is outside the KB")
            })?;
            let plan = self.kb.computation_plan_for(derived).ok_or_else(|| {
                format!(
                    "precondition derived value {} has no trusted plan",
                    derived.name
                )
            })?;
            let id = self.kb.computation_id_for(derived).ok_or_else(|| {
                format!(
                    "precondition derived value {} has no stable computation identity",
                    derived.name
                )
            })?;
            if id.0 != index {
                return Err(format!(
                    "precondition derived value {} has mismatched computation identity {}",
                    derived.name, id.0
                ));
            }
            self.computation_ids.push(id);
            self.collect(
                &derived.tree,
                plan.scope.fact_limit,
                plan.scope.derived_limit,
            )?;
            self.visiting.remove(&index);
            self.completed.insert(index);
            Ok(())
        }

        fn collect(
            &mut self,
            node: &logic_engine::compute::DerivationNode,
            fact_limit: u64,
            before: usize,
        ) -> Result<(), String> {
            use logic_engine::compute::DerivationNode as Node;
            match node {
                Node::Leaf { fact_id, .. } => {
                    if fact_id.0 >= fact_limit {
                        return Err(format!(
                            "precondition fact {} is outside computation scope {fact_limit}",
                            fact_id.0
                        ));
                    }
                    if self.kb.fact(*fact_id).is_none() {
                        return Err(format!(
                            "precondition fact {} is absent from the KB",
                            fact_id.0
                        ));
                    }
                    if !self.fact_ids.contains(fact_id) {
                        self.fact_ids.push(*fact_id);
                    }
                }
                Node::Op { operands, .. } => {
                    for operand in operands {
                        self.collect(operand, fact_limit, before)?;
                    }
                }
                Node::Round { operand, .. }
                | Node::ToScientific { operand, .. }
                | Node::ToPercent { operand, .. }
                | Node::ToCurrency { operand, .. } => {
                    self.collect(operand, fact_limit, before)?;
                }
                Node::DerivedRef { name, .. } => {
                    let visible = self.kb.derived_bindings().get(..before).ok_or_else(|| {
                        format!(
                            "precondition derived scope {before} exceeds {} bindings",
                            self.kb.derived_bindings().len()
                        )
                    })?;
                    let dependency = visible
                        .iter()
                        .rposition(|candidate| candidate.name == *name)
                        .ok_or_else(|| {
                            format!("precondition derived reference {name} has no predecessor")
                        })?;
                    self.collect_derived(dependency)?;
                }
                Node::Lit { .. } => {}
            }
            Ok(())
        }
    }

    let mut collector = DependencyCollector {
        kb,
        visiting: HashSet::new(),
        completed: HashSet::new(),
        computation_ids: Vec::new(),
        fact_ids: Vec::new(),
    };
    collector.collect(tree, fact_limit, derived_limit)?;
    Ok(FormulaGuardDependencies {
        computation_ids: collector.computation_ids,
        fact_ids: collector.fact_ids,
    })
}

/// Fold a formula's multi-step `let`-bindings (RS-2) into a SINGLE effective
/// body by in-order substitution: each step's expression is expanded against
/// the already-expanded earlier steps, then the final body is expanded against
/// all of them. The result names only the formula's parameters (plus numbers
/// and nested formula applications), so the RS-1 param-substitution and
/// formula-calls-formula expansion consume it unchanged — a multi-step body is
/// surface sugar for the equivalent nested single expression. A formula with no
/// steps returns its body verbatim. Every emitted node is charged against the
/// shared `budget`, so an adversarial step chain (each step doubling the last)
/// trips [`LowerError::FormulaExpansionTooLarge`] instead of exploding.
fn effective_body(
    fd: &FormulaDef,
    budget: &mut usize,
    node_depth: usize,
) -> Result<ExprAst, LowerError> {
    if fd.steps.is_empty() {
        return Ok(fd.body.clone());
    }
    let mut step_subst: HashMap<String, ExprAst> = HashMap::new();
    for step in &fd.steps {
        // Expand this step against the already-inlined earlier steps, then bind
        // its (now step-free) value under its name for the steps/body that follow.
        let expanded = substitute_expr(&step.expr, &step_subst, budget, node_depth)?;
        step_subst.insert(step.name.clone(), expanded);
    }
    substitute_expr(&fd.body, &step_subst, budget, node_depth)
}

/// Substitute parameter references in a formula body with their bound argument
/// expressions. A [`ExprAst::Ref`] naming a parameter becomes the bound
/// expression; a non-parameter identifier is left as-is (validation already
/// proved every identifier is a parameter, so this branch is defensive). An
/// [`ExprAst::Agg`] slot naming a parameter is rewritten to the bound slot name
/// when the binding is itself a slot reference (an aggregation folds a named
/// slot, so only a `Ref` binding is meaningful there).
fn substitute_expr(
    expr: &ExprAst,
    subst: &HashMap<String, ExprAst>,
    budget: &mut usize,
    node_depth: usize,
) -> Result<ExprAst, LowerError> {
    // Charge for the node we are about to emit. Every substituted node counts
    // against the shared expansion budget, so a body that duplicates a bound
    // subtree (`x * x`) can only do so until the cap trips — the exponential tree
    // is never fully materialised.
    charge(budget)?;
    // Bound the descent too: a formula body (or a bound argument) may be a deep
    // operator spine, and the size budget alone only trips at the BOTTOM of the
    // descent — too late to prevent a stack overflow (see [`FORMULA_MAX_NODE_DEPTH`]).
    let d = descend(node_depth)?;
    Ok(match expr {
        // A parameter reference expands to its bound argument subtree — cloned
        // THROUGH the budget so a large binding cannot be duplicated for free. This
        // is the guarded version of the old `.clone()`; the second `x` in `x * x`
        // is what trips the cap on an adversarial composition.
        ExprAst::Ref(name) => match subst.get(name) {
            Some(bound) => charged_clone(bound, budget, d)?,
            None => expr.clone(),
        },
        ExprAst::Lit(_) | ExprAst::ExactLit(_) => expr.clone(),
        ExprAst::Agg(op, slot) => match subst.get(slot) {
            Some(ExprAst::Ref(bound)) => ExprAst::Agg(*op, bound.clone()),
            _ => expr.clone(),
        },
        ExprAst::Bin(op, a, b) => ExprAst::Bin(
            *op,
            Box::new(substitute_expr(a, subst, budget, d)?),
            Box::new(substitute_expr(b, subst, budget, d)?),
        ),
        ExprAst::Compare(op, a, b) => ExprAst::Compare(
            *op,
            Box::new(substitute_expr(a, subst, budget, d)?),
            Box::new(substitute_expr(b, subst, budget, d)?),
        ),
        ExprAst::Call2(f, a, b) => ExprAst::Call2(
            *f,
            Box::new(substitute_expr(a, subst, budget, d)?),
            Box::new(substitute_expr(b, subst, budget, d)?),
        ),
        ExprAst::Abs(a) => ExprAst::Abs(Box::new(substitute_expr(a, subst, budget, d)?)),
        ExprAst::Floor(a) => ExprAst::Floor(Box::new(substitute_expr(a, subst, budget, d)?)),
        ExprAst::Ceil(a) => ExprAst::Ceil(Box::new(substitute_expr(a, subst, budget, d)?)),
        ExprAst::Round(a) => ExprAst::Round(Box::new(substitute_expr(a, subst, budget, d)?)),
        ExprAst::RoundTo(a, n) => {
            ExprAst::RoundTo(Box::new(substitute_expr(a, subst, budget, d)?), *n)
        }
        ExprAst::ToScientific(a, n) => {
            ExprAst::ToScientific(Box::new(substitute_expr(a, subst, budget, d)?), *n)
        }
        ExprAst::ToPercent(a, n) => {
            ExprAst::ToPercent(Box::new(substitute_expr(a, subst, budget, d)?), *n)
        }
        ExprAst::ToCurrency(a, code, n) => ExprAst::ToCurrency(
            Box::new(substitute_expr(a, subst, budget, d)?),
            code.clone(),
            *n,
        ),
        ExprAst::Trunc(a) => ExprAst::Trunc(Box::new(substitute_expr(a, subst, budget, d)?)),
        ExprAst::Sign(a) => ExprAst::Sign(Box::new(substitute_expr(a, subst, budget, d)?)),
        ExprAst::Call(f, a) => ExprAst::Call(*f, Box::new(substitute_expr(a, subst, budget, d)?)),
        // Substitute into a formula application's ARGUMENTS, preserving the callee
        // name. This is what makes `formula ratio(numerator, denominator) =
        // quotient(numerator, denominator)` compose: applying `ratio(a, b)`
        // substitutes `numerator → a`, `denominator → b` INSIDE the nested
        // `quotient(numerator, denominator)`, yielding `quotient(a, b)` — which the
        // expansion pass then resolves in turn.
        ExprAst::Apply(name, args) => {
            let mut out = Vec::with_capacity(args.len());
            for a in args {
                out.push(substitute_expr(a, subst, budget, d)?);
            }
            ExprAst::Apply(name.clone(), out)
        }
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile;
    use logic_engine::{enumerate_all, search, SearchMode, SearchResult};
    use std::str::FromStr;

    // ---- ADJ-FORMULA-LIBRARIES rung-0: formulabook / formula ----

    #[test]
    fn formula_applies_and_carries_its_cited_provenance() {
        // A single-file program that DEFINES a provenanced formula, binds its
        // variables from `observe`d facts, and APPLIES it — the whole rung-0 loop.
        // The engine computes 70 / 1.75² = 22.857 on the CPU, and the derived value
        // carries the formula's WHO citation (source non-empty, trust authoritative).
        let src = r#"
            dictionary bmi_vocab {
                define body_mass : finding
                define height    : finding
                define bmi       : finding
            }
            formulabook body_metrics {
                use bmi_vocab
                formula bmi(body_mass, height) = body_mass / (height * height)
                    source "BMI is weight in kilograms divided by the square of height in metres."
                    locator "https://www.who.int/health-topics/obesity"
                    trust authoritative
            }
            observe body_mass(70)
            observe height(1.75)
            ? bmi(body_mass, height)
        "#;
        let lowered = compile(src).unwrap();
        // A formula application is a derived value, not a differential query.
        assert!(
            lowered.queries.is_empty(),
            "formula query is not a hypothesis"
        );
        let d = lowered
            .kb
            .derived_for("bmi")
            .expect("the formula bound a derived `bmi`");
        assert!(
            (d.value - 22.857).abs() < 0.01,
            "expected ≈22.857, got {}",
            d.value
        );
        let prov = d
            .provenance
            .as_ref()
            .expect("derivation carries provenance");
        assert!(!prov.source.is_empty(), "the WHO source span is attached");
        assert_eq!(
            prov.annotations.get("trust").map(String::as_str),
            Some("authoritative")
        );
        assert_eq!(
            prov.locator.as_deref(),
            Some("https://www.who.int/health-topics/obesity")
        );
    }

    #[test]
    fn formula_rebinds_to_differently_named_arguments() {
        // The parameters are FORMAL: applying `bmi(weight, stature)` substitutes
        // param→argument, so the engine reads the `weight`/`stature` slots even
        // though the formula was written over `body_mass`/`height`.
        let src = r#"
            formulabook m {
                formula bmi(body_mass, height) = body_mass / (height * height)
                    source "WHO BMI definition." trust authoritative
            }
            observe weight(80)
            observe stature(2)
            ? bmi(weight, stature)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("bmi").unwrap();
        assert!(
            (d.value - 20.0).abs() < 1e-9,
            "80 / 2² = 20, got {}",
            d.value
        );
    }

    #[test]
    fn formula_free_variable_is_a_clean_scoping_error() {
        // `b` is not a declared parameter — a stray identifier must be rejected,
        // never silently mis-bound to some observed slot at apply time.
        let src = r#"
            formulabook m {
                formula f(a) = a + b
                    source "x" trust authoritative
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::FormulaFreeVariable { ref variable, .. })
                    if variable == "b"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn shipped_formula_without_provenance_is_rejected() {
        // The provenance-required lint: a formula is a claim about the world and
        // may not enter a library unsourced.
        let src = r#"
            formulabook m {
                formula f(a) = a + a
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::FormulaMissingProvenance { ref formula })
                    if formula == "f"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn three_parameter_formula_applies() {
        // Arity > 2: a mean-arterial-pressure-shaped 3-parameter formula. Confirms
        // parameters bind positionally and the body substitutes all three.
        let src = r#"
            formulabook hemo {
                formula weighted3(a, b, c) = (a + b + c) / 3
                    source "arithmetic mean of three readings" trust authoritative
            }
            observe a(3)
            observe b(6)
            observe c(9)
            ? weighted3(a, b, c)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("weighted3").unwrap();
        assert!(
            (d.value - 6.0).abs() < 1e-9,
            "(3+6+9)/3 = 6, got {}",
            d.value
        );
    }

    #[test]
    fn formulabook_round_trips_through_the_parser() {
        // Round-trip render: the surface `formulabook` parses to exactly the
        // expected typed AST — name, parameters, body shape, and the provenance
        // annotations — so a downstream consumer (formatter, doc-gen) can rebuild it.
        let program = crate::parse(
            "formulabook m {\n\
               use v\n\
               formula bmi(body_mass, height) = body_mass / (height * height)\n\
                 source \"WHO\" locator \"loc\" trust authoritative\n\
             }\n",
        )
        .unwrap();
        let fb = program
            .statements
            .iter()
            .find(|s| matches!(s, Statement::Formulabook { .. }))
            .expect("a formulabook statement");
        let Statement::Formulabook {
            name,
            uses,
            formulas,
            ..
        } = fb
        else {
            unreachable!()
        };
        assert_eq!(name, "m");
        assert_eq!(uses, &vec!["v".to_string()]);
        assert_eq!(formulas.len(), 1);
        let f = &formulas[0];
        assert_eq!(f.name, "bmi");
        assert_eq!(
            f.params,
            vec!["body_mass".to_string(), "height".to_string()]
        );
        // body = body_mass / (height * height)
        assert_eq!(
            f.body,
            ExprAst::Bin(
                ArithOp::Div,
                Box::new(ExprAst::Ref("body_mass".into())),
                Box::new(ExprAst::Bin(
                    ArithOp::Mul,
                    Box::new(ExprAst::Ref("height".into())),
                    Box::new(ExprAst::Ref("height".into())),
                )),
            )
        );
        assert_eq!(
            f.annotations,
            vec![
                Annotation::Source("WHO".into()),
                Annotation::Locator("loc".into()),
                Annotation::Meta {
                    key: "trust".into(),
                    value: "authoritative".into(),
                },
            ]
        );
    }

    #[test]
    fn formula_end_to_end_via_import_of_the_shipped_library() {
        // The real consumer surface: `import "bmi.adj"` + bind + apply. Uses the
        // SHIPPED library file (loaded from disk) through an in-memory provider, so
        // this test also proves `code/specs/data/adj-formula-stdlib/clinical/bmi.adj`
        // parses, lints (provenance-required), and computes.
        use crate::{compile_with_imports, ImportLimits, ImportProvider};
        use std::collections::HashMap;

        struct Mem {
            files: HashMap<String, String>,
        }
        impl ImportProvider for Mem {
            fn resolve(&self, _importer: &str, literal: &str) -> Result<String, String> {
                self.files
                    .contains_key(literal)
                    .then(|| literal.to_string())
                    .ok_or_else(|| format!("no such file: {literal}"))
            }
            fn load(&self, canonical: &str) -> Result<String, String> {
                self.files
                    .get(canonical)
                    .cloned()
                    .ok_or_else(|| format!("no such file: {canonical}"))
            }
        }

        let bmi_lib = include_str!("../../../../specs/data/adj-formula-stdlib/clinical/bmi.adj");
        let consumer = "import \"bmi.adj\"\n\
                        observe body_mass(70)\n\
                        observe height(1.75)\n\
                        ? bmi(body_mass, height)\n";
        let mut files = HashMap::new();
        files.insert("bmi.adj".to_string(), bmi_lib.to_string());
        files.insert("consumer.adj".to_string(), consumer.to_string());
        let provider = Mem { files };

        let lowered =
            compile_with_imports("consumer.adj", &provider, ImportLimits::default()).unwrap();
        let d = lowered
            .kb
            .derived_for("bmi")
            .expect("applied imported formula");
        assert!(
            (d.value - 22.857).abs() < 0.01,
            "expected ≈22.857, got {}",
            d.value
        );
        let prov = d.provenance.as_ref().expect("carries the library citation");
        assert!(
            prov.source.contains("weight") || prov.source.contains("BMI"),
            "WHO source span attached: {}",
            prov.source
        );
        assert_eq!(
            prov.annotations.get("trust").map(String::as_str),
            Some("authoritative")
        );
    }

    #[test]
    fn comparison_formula_end_to_end_true_and_false() {
        // FL-8: a formula whose body is a comparison, not arithmetic — the
        // full parse → lower → compute pipeline, exactly like an arithmetic
        // formula, just with a `formula_relation` that has a trailing relop.
        let src = r#"
            formulabook comparisons {
                formula greater_than(a, b) = a > b
                    source "A quantity a is said to be greater than b if a is larger than b, written a>b."
                    locator "https://mathworld.wolfram.com/Greater.html"
                    trust authoritative
            }
            observe a(5)
            observe b(3)
            ? greater_than(a, b)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered
            .kb
            .derived_for("greater_than")
            .expect("applied comparison formula");
        assert_eq!(d.value, 1.0, "5 > 3 is true");
        let prov = d.provenance.as_ref().expect("carries the library citation");
        assert!(prov.source.contains("greater than"));
        assert_eq!(
            prov.annotations.get("trust").map(String::as_str),
            Some("authoritative")
        );

        let src_false = r#"
            formulabook comparisons {
                formula greater_than(a, b) = a > b
                    source "A quantity a is said to be greater than b if a is larger than b, written a>b."
                    locator "https://mathworld.wolfram.com/Greater.html"
                    trust authoritative
            }
            observe a(3)
            observe b(5)
            ? greater_than(a, b)
        "#;
        let lowered_false = compile(src_false).unwrap();
        let d_false = lowered_false
            .kb
            .derived_for("greater_than")
            .expect("applied comparison formula");
        assert_eq!(d_false.value, 0.0, "3 > 5 is false");
    }

    #[test]
    fn comparison_formula_rejects_mismatched_dimensions() {
        // The dimension check is enforced at APPLY time, same as arithmetic —
        // comparing a plain count to a dollar amount is the same category
        // error `+`/`-` already reject: a clean, loud compile error, never a
        // silently-wrong true/false.
        let src = r#"
            formulabook comparisons {
                formula greater_than(a, b) = a > b
                    source "A quantity a is said to be greater than b if a is larger than b, written a>b."
                    locator "https://mathworld.wolfram.com/Greater.html"
                    trust authoritative
            }
            observe a(quantity(5, usd))
            observe b(3)
            ? greater_than(a, b)
        "#;
        let err = compile(src).unwrap_err();
        let message = format!("{err:?}");
        assert!(
            message.contains("DimensionMismatch"),
            "expected a DimensionMismatch, got {message}"
        );
    }

    // ---- FL-10 (§3D): `symbolic … for <var>` — rung-0 of the CAS-wiring rung ----

    #[test]
    fn symbolic_solves_a_linear_equation_and_carries_its_cited_provenance() {
        // Ohm's law, solved for resistance: V = I·R  ⇒  R = V / I. Confirms the
        // whole rung-0 loop goes through the REAL CAS entry point
        // (`cas_solve::solve_linear`), not a bespoke evaluator, and that the
        // solved value carries the clause's own citation exactly like a plain
        // `formula` application does.
        let src = r#"
            formulabook electricity_laws {
                symbolic resistance_from_ohms_law(voltage, current) { voltage == current * resistance } for resistance
                    source "For many conductors of electricity, the electric current which will flow through them is directly proportional to the voltage applied to them."
                    locator "https://hyperphysics.gsu.edu/hbase/electric/ohmlaw.html"
                    trust authoritative
            }
            observe voltage(12)
            observe current(3)
            ? resistance_from_ohms_law(voltage, current)
        "#;
        let lowered = compile(src).unwrap();
        assert!(
            lowered.queries.is_empty(),
            "a symbolic application is not a hypothesis query"
        );
        let d = lowered
            .kb
            .derived_for("resistance_from_ohms_law")
            .expect("the symbolic clause bound a derived value");
        assert!(
            (d.value - 4.0).abs() < 1e-9,
            "12V / 3A = 4Ω, got {}",
            d.value
        );
        let prov = d
            .provenance
            .as_ref()
            .expect("derivation carries the symbolic clause's provenance");
        assert!(!prov.source.is_empty());
        assert_eq!(
            prov.annotations.get("trust").map(String::as_str),
            Some("authoritative")
        );
        assert_eq!(
            prov.locator.as_deref(),
            Some("https://hyperphysics.gsu.edu/hbase/electric/ohmlaw.html")
        );
    }

    #[test]
    fn symbolic_solves_to_a_non_integer_rational_result() {
        // Exercises the `IRNode::Rational` branch of the solved-answer bridge:
        // `total == 2 * portion` solved for `portion` with `total = 7` yields
        // the EXACT fraction 7/2, not a rounded 3 or 4.
        let src = r#"
            formulabook m {
                symbolic half(total) { total == 2 * portion } for portion
                    source "half of a total" trust authoritative
            }
            observe total(7)
            ? half(total)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("half").unwrap();
        assert!((d.value - 3.5).abs() < 1e-9, "7/2 = 3.5, got {}", d.value);
    }

    #[test]
    fn symbolic_rebinds_to_differently_named_arguments() {
        // Parameters are FORMAL, exactly like `formula`: applying with
        // differently-named slots still binds correctly.
        let src = r#"
            formulabook m {
                symbolic ohms(v, i) { v == i * r } for r
                    source "Ohm's law" trust authoritative
            }
            observe potential(9)
            observe amps(3)
            ? ohms(potential, amps)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("ohms").unwrap();
        assert!((d.value - 3.0).abs() < 1e-9, "9 / 3 = 3, got {}", d.value);
    }

    #[test]
    fn symbolic_target_as_its_own_parameter_is_a_clean_error() {
        // Rung-0 is bind-then-solve: a name cannot be both a caller-supplied
        // known (a parameter) and the one unknown being solved for.
        let src = r#"
            formulabook m {
                symbolic bad(resistance, current) { voltage == current * resistance } for resistance
                    source "x" trust authoritative
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicTargetIsParameter { ref variable, .. })
                    if variable == "resistance"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_target_that_is_also_observed_is_a_clean_error() {
        // The target is the UNKNOWN the equation solves FOR — a program that
        // also `observe`s it is contradictory intent (§3D step 1), never
        // silently resolved one way or the other.
        let src = r#"
            formulabook m {
                symbolic ohms(v, i) { v == i * r } for r
                    source "Ohm's law" trust authoritative
            }
            observe potential(9)
            observe amps(3)
            observe r(100)
            ? ohms(potential, amps)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicTargetAlreadyBound { ref variable, .. })
                    if variable == "r"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_free_variable_is_a_clean_scoping_error() {
        // `stray` is neither a declared parameter nor the solve-for target.
        let src = r#"
            formulabook m {
                symbolic bad(a) { a == stray * target } for target
                    source "x" trust authoritative
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicFreeVariable { ref variable, .. })
                    if variable == "stray"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn shipped_symbolic_without_provenance_is_rejected() {
        let src = r#"
            formulabook m {
                symbolic bad(a) { a == target } for target
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicMissingProvenance { ref symbolic })
                    if symbolic == "bad"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_target_multiplied_by_itself_is_rejected_as_nonlinear() {
        // Rung-0 is linear-only (§3D): `target * target` is quadratic, out of
        // scope until a later rung.
        let src = r#"
            formulabook m {
                symbolic area(a) { a == target * target } for target
                    source "x" trust authoritative
            }
            observe a(9)
            ? area(a)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicNonLinear { ref symbolic })
                    if symbolic == "area"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_with_no_solution_for_the_bound_values_is_a_clean_error() {
        // `x == x + k` with k bound to 1 reduces to `0 == -1`: no value of `x`
        // satisfies it for this binding — a SINGULAR system. A clean
        // abstention-shaped error, never a silently wrong answer.
        let src = r#"
            formulabook m {
                symbolic never(k) { x == x + k } for x
                    source "x" trust authoritative
            }
            observe k(1)
            ? never(k)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicUnsolvable { ref symbolic })
                    if symbolic == "never"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_indeterminate_for_every_value_of_the_target_is_a_clean_error() {
        // `x + k == x + k` reduces to `0 == 0`: EVERY value of `x` satisfies it
        // — ALSO a singular system, per `solve_linear_system`'s contract
        // (`SymbolicUnsolvable` covers both "no solution" and "every value
        // works", since the underlying solver cannot tell them apart). Rung-0
        // (which always answers with exactly one value) has nothing single to
        // bind either way.
        let src = r#"
            formulabook m {
                symbolic always(k) { x + k == x + k } for x
                    source "x" trust authoritative
            }
            observe k(1)
            ? always(k)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicUnsolvable { ref symbolic })
                    if symbolic == "always"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_body_applying_a_formula_is_rejected() {
        // Rung-0 explicitly excludes formula composition inside a symbolic
        // equation (§3D) — the equation solver reasons over `+ − × ÷` only.
        let src = r#"
            formulabook m {
                formula doubled(x) = x * 2
                    source "x" trust authoritative
                symbolic bad(a) { a == doubled(target) } for target
                    source "x" trust authoritative
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicApplicationUnsupported { ref symbolic })
                    if symbolic == "bad"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn symbolic_wrong_arity_is_a_clean_error() {
        let src = r#"
            formulabook m {
                symbolic ohms(v, i) { v == i * r } for r
                    source "x" trust authoritative
            }
            observe potential(9)
            ? ohms(potential)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::SymbolicArity {
                    ref symbolic,
                    expected: 2,
                    got: 1,
                }) if symbolic == "ohms"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn checked_i64_rejects_the_i64_min_boundary() {
        // `i64::MIN` parses successfully from its own decimal string, but
        // `Frac::new`/`symbolic_ir::rat` negate a negative denominator with
        // plain `i64` arithmetic — `-i64::MIN` overflows `i64` — so this
        // boundary must be rejected here, not passed through, or a crafted
        // equation whose coefficient lands exactly on it panics (debug) or
        // silently corrupts the solved sign (release).
        use bignum_core::BigInteger;
        assert_eq!(checked_i64(&BigInteger::from_i128(i64::MIN as i128)), None);
        assert_eq!(
            checked_i64(&BigInteger::from_i128((i64::MIN as i128) + 1)),
            Some(i64::MIN + 1)
        );
        assert_eq!(checked_i64(&BigInteger::from_i128(0)), Some(0));
        assert_eq!(
            checked_i64(&BigInteger::from_i128(i64::MAX as i128)),
            Some(i64::MAX)
        );
    }

    // ---- FL-9: floor/mod on the plain-arithmetic surface ----

    #[test]
    fn floor_builtin_computes_the_greatest_integer_at_most_x() {
        let src = r#"
            formulabook place_value {
                formula tens(n) = floor(n / 10)
                    source "positional notation" trust consensus
            }
            observe n(47)
            ? tens(n)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("tens").expect("applied floor");
        assert_eq!(d.value, 4.0, "floor(47 / 10) = 4");
    }

    #[test]
    fn mod_builtin_computes_the_remainder_carrying_the_dividends_sign() {
        let src = r#"
            formulabook place_value {
                formula ones(n) = mod(n, 10)
                    source "positional notation" trust consensus
            }
            observe n(47)
            ? ones(n)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("ones").expect("applied mod");
        assert_eq!(d.value, 7.0, "47 mod 10 = 7");
    }

    #[test]
    fn floor_and_mod_compose_to_recover_the_original_number() {
        // The DECOMPOSE direction place-value.adj's own header names as a
        // follow-up: tens*10 + ones must round-trip the original value.
        let src = r#"
            formulabook place_value {
                formula tens(n) = floor(n / 10)
                    source "positional notation" trust consensus
                formula ones(n) = mod(n, 10)
                    source "positional notation" trust consensus
                formula recomposed(n) = tens(n) * 10 + ones(n)
                    source "positional notation" trust consensus
            }
            observe n(83)
            ? recomposed(n)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered
            .kb
            .derived_for("recomposed")
            .expect("applied composed floor/mod");
        assert_eq!(d.value, 83.0, "floor(83/10)*10 + 83 mod 10 = 83");
    }

    #[test]
    fn floor_wrong_arity_is_a_clean_error() {
        // The arity check runs at EXPANSION time (when the formula is actually
        // applied), not declaration time, matching every other built-in — so
        // the query is what triggers it, same as `arity_mismatch_in_
        // application_is_a_clean_error` for a user formula.
        let src = r#"
            formulabook bad {
                formula broken(a, b) = floor(a, b)
                    source "x" trust consensus
            }
            observe a(1)
            observe b(2)
            ? broken(a, b)
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::FormulaArity {
                    ref formula, expected: 1, got: 2
                })) if formula == "floor"
            ),
            "floor takes exactly one argument"
        );
    }

    #[test]
    fn mod_wrong_arity_is_a_clean_error() {
        let src = r#"
            formulabook bad {
                formula broken(a) = mod(a)
                    source "x" trust consensus
            }
            observe a(1)
            ? broken(a)
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::FormulaArity {
                    ref formula, expected: 2, got: 1
                })) if formula == "mod"
            ),
            "mod takes exactly two arguments"
        );
    }

    // ---- FL-11: min/max on the plain-arithmetic surface ----

    #[test]
    fn max_builtin_computes_the_larger_of_two_named_quantities() {
        let src = r#"
            formulabook spread {
                formula range_two(a, b) = max(a, b) - min(a, b)
                    source "measures of spread" trust consensus
            }
            observe a(3)
            observe b(9)
            ? range_two(a, b)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("range_two").expect("applied max/min");
        assert_eq!(d.value, 6.0, "max(3, 9) - min(3, 9) = 9 - 3 = 6");
    }

    #[test]
    fn min_builtin_picks_the_first_argument_when_it_is_smaller() {
        let src = r#"
            formulabook spread {
                formula smaller(a, b) = min(a, b)
                    source "measures of spread" trust consensus
            }
            observe a(2)
            observe b(5)
            ? smaller(a, b)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("smaller").expect("applied min");
        assert_eq!(d.value, 2.0, "min(2, 5) = 2");
    }

    #[test]
    fn max_wrong_arity_is_a_clean_error() {
        // `max(5)` (a single NON-identifier argument) rather than `max(a)`:
        // `agg` only ever matches exactly one bare IDENT, so a literal argument
        // falls through to `apply` and actually reaches the arity check below,
        // instead of being silently swallowed as a one-slot aggregation.
        let src = r#"
            formulabook bad {
                formula broken(a) = max(5)
                    source "x" trust consensus
            }
            observe a(1)
            ? broken(a)
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::FormulaArity {
                    ref formula, expected: 2, got: 1
                })) if formula == "max"
            ),
            "max takes exactly two arguments"
        );
    }

    #[test]
    fn min_wrong_arity_is_a_clean_error() {
        let src = r#"
            formulabook bad {
                formula broken(a, b, c) = min(a, b, c)
                    source "x" trust consensus
            }
            observe a(1)
            observe b(2)
            observe c(3)
            ? broken(a, b, c)
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::FormulaArity {
                    ref formula, expected: 2, got: 3
                })) if formula == "min"
            ),
            "min takes exactly two arguments"
        );
    }

    // ---- REL-2: relational recall (relate edges + binding queries) ----

    /// Pull the single logic variable out of a lowered query goal, so a test can
    /// read its binding from a proof's substitution.
    fn query_var(q: &CoreTerm) -> LogicVar {
        match q {
            CoreTerm::Compound { args, .. } => args
                .iter()
                .find_map(|a| match a {
                    CoreTerm::Var(v) => Some(v.clone()),
                    _ => None,
                })
                .expect("query goal has a variable"),
            _ => panic!("expected a compound query goal"),
        }
    }

    #[test]
    fn relate_edge_lowers_to_a_provenanced_fact() {
        let src = r#"
            relate deficient_in(tay_sachs, hexosaminidase_a)
                source "Tay-Sachs results from deficient hexosaminidase A."
                trust authoritative
        "#;
        let lowered = compile(src).unwrap();
        // The edge became a Fact carrying its citation as provenance.
        let dag = enumerate_all(
            &compound(
                "deficient_in",
                vec![core_atom("tay_sachs"), core_atom("hexosaminidase_a")],
            ),
            &lowered.kb,
        );
        assert_eq!(dag.proofs.len(), 1, "the ground edge is a fact in the KB");
    }

    #[test]
    fn forward_recall_binds_the_enzyme_with_a_proof() {
        // "Which enzyme is deficient in Tay-Sachs?" — the single-hop binding query.
        let src = r#"
            relate deficient_in(tay_sachs, hexosaminidase_a) trust authoritative
            relate deficient_in(gaucher, glucocerebrosidase) trust authoritative
            ? deficient_in(tay_sachs, $Enzyme)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(
            dag.proofs.len(),
            1,
            "exactly one enzyme is deficient in Tay-Sachs"
        );
        assert_eq!(
            dag.proofs[0].bindings.walk_var(&v),
            core_atom("hexosaminidase_a")
        );
    }

    #[test]
    fn reverse_lookup_is_free() {
        // "Which disease lacks hexosaminidase A?" — variable on the other side.
        let src = r#"
            relate deficient_in(tay_sachs, hexosaminidase_a) trust authoritative
            relate deficient_in(gaucher, glucocerebrosidase) trust authoritative
            ? deficient_in($Disease, hexosaminidase_a)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(dag.proofs.len(), 1);
        assert_eq!(dag.proofs[0].bindings.walk_var(&v), core_atom("tay_sachs"));
    }

    #[test]
    fn recall_abstains_on_an_ungrounded_disease() {
        // No grounded edge → no proofs → UNKNOWN (the honest failure mode).
        let src = r#"
            relate deficient_in(tay_sachs, hexosaminidase_a) trust authoritative
            ? deficient_in(niemann_pick, $Enzyme)
        "#;
        let lowered = compile(src).unwrap();
        let dag = enumerate_all(&lowered.queries[0], &lowered.kb);
        assert!(
            dag.proofs.is_empty(),
            "must abstain, not fabricate an enzyme"
        );
    }

    // ---- ADJ-TABLES RS-5: the `table` construct ----

    #[test]
    fn table_rows_lower_to_provenanced_relations() {
        // Each `row` becomes a ground relation `length_to_metres(unit, metres)`
        // carrying the table's provenance — so an exact lookup is the ordinary
        // binding query, and the answer names the table's citation as its proof.
        let src = r#"
            table length_to_metres {
                columns unit, metres
                row (foot, 0.3048)
                row (mile, 1609.344)
                source "Defined with respect to meter"
                locator "https://example.test/nist"
                trust authoritative
            }
            ? length_to_metres(foot, $Metres)
        "#;
        let lowered = compile(src).unwrap();
        // A table is data, not a hypothesis differential.
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(
            dag.proofs.len(),
            1,
            "exactly one row matches the key `foot`"
        );
        // NX-2: a fractional cell binds as an EXACT decimal, not a lossy `f64` (a distinct
        // `Number` variant). Preserving the exact value is the whole intent — `0.3048` is stored
        // with every digit, and only the *rendering* falls back to the f64 form when it fits.
        assert_eq!(
            dag.proofs[0].bindings.walk_var(&v),
            CoreTerm::Num(CoreNumber::Exact(
                bignum_core::BigDecimal::from_str("0.3048").unwrap()
            ))
        );
        // The answer's proof is a table row whose Fact carries the citation.
        let fid = dag.proofs[0].via_facts[0];
        let prov = &lowered.kb.fact(fid).expect("row fact exists").provenance;
        assert_eq!(prov.source, "Defined with respect to meter");
        assert_eq!(
            prov.annotations.get("trust").map(String::as_str),
            Some("authoritative")
        );
    }

    #[test]
    fn table_absent_key_has_no_proof() {
        let src = r#"
            table length_to_metres {
                columns unit, metres
                row (foot, 0.3048)
                source "Defined with respect to meter"
                trust authoritative
            }
            ? length_to_metres(furlong, $Metres)
        "#;
        let lowered = compile(src).unwrap();
        let dag = enumerate_all(&lowered.queries[0], &lowered.kb);
        assert!(dag.proofs.is_empty(), "a key not in the table abstains");
    }

    #[test]
    fn table_string_cell_lowers_to_a_string_term() {
        // A quoted cell lowers to a Str term (not an atom), so a label column is
        // representable alongside numeric factors.
        let src = r#"
            table unit_symbol {
                columns unit, symbol
                row (metre, "m")
                source "SI base unit of length"
                trust authoritative
            }
            ? unit_symbol(metre, $Symbol)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(dag.proofs.len(), 1);
        assert_eq!(
            dag.proofs[0].bindings.walk_var(&v),
            CoreTerm::Str("m".into())
        );
    }

    #[test]
    fn table_row_arity_mismatch_is_a_clean_error() {
        let src = r#"
            table length_to_metres {
                columns unit, metres
                row (foot, 0.3048, extra)
                source "Defined with respect to meter"
                trust authoritative
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::TableArity {
                    expected: 2,
                    row: 0,
                    got: 3,
                    ..
                })
            ),
            "a wrong-length row is a clean TableArity error, got {err:?}"
        );
    }

    #[test]
    fn table_without_source_is_rejected() {
        let src = r#"
            table length_to_metres {
                columns unit, metres
                row (foot, 0.3048)
            }
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::TableMissingProvenance { .. })
            ),
            "an unsourced table is rejected (the write gate), got {err:?}"
        );
    }

    #[test]
    fn rule_derives_a_head_from_body_facts() {
        // The keystone: a `rule { head: … when: … }` lets the ENGINE DERIVE the head
        // when its body holds — so domain rulebooks (contraindications, step-therapy)
        // live in ADJ and the engine derives consequences from per-case facts, no host
        // code. Here: every pregnancy-excluded drug is derived contraindicated.
        let src = r#"
            relate pregnant(present)
            relate pregnancy_excludes(moxifloxacin)
            relate pregnancy_excludes(tmp_smx)
            rule { head: contraindicated($D) when: pregnant(present), pregnancy_excludes($D) }
            ? contraindicated($X)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(
            dag.proofs.len(),
            2,
            "both pregnancy-excluded drugs are derived"
        );
        assert!(dag
            .proofs
            .iter()
            .any(|p| p.bindings.walk_var(&v) == core_atom("moxifloxacin")));
        assert!(dag
            .proofs
            .iter()
            .any(|p| p.bindings.walk_var(&v) == core_atom("tmp_smx")));
    }

    #[test]
    fn rule_negation_as_failure_excludes_when_the_negated_goal_holds() {
        // `not <lit>` is negation-as-failure: `safe(D)` holds only for a β-lactam that
        // is NOT (derivably) contraindicated. ampicillin is contraindicated → not-safe;
        // ceftriaxone is the only safe drug.
        let src = r#"
            relate betalactam(ceftriaxone)
            relate betalactam(ampicillin)
            relate contraindicated(ampicillin)
            rule { head: safe($D) when: betalactam($D), not contraindicated($D) }
            ? safe($X)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(
            dag.proofs.len(),
            1,
            "only the non-contraindicated β-lactam is safe"
        );
        assert_eq!(
            dag.proofs[0].bindings.walk_var(&v),
            core_atom("ceftriaxone")
        );
    }

    #[test]
    fn rule_carries_its_grounding_provenance() {
        // A grounded rule keeps its citation (byte-quote + trust), so a CAS rulebook is
        // byte-traceable — the same provenance contract `relate` edges carry.
        let src = r#"
            rule { head: contraindicated($D) when: pregnant(present), excludes($D)
                   source "Pregnancy contraindicates fluoroquinolones (FDA label)."
                   trust authoritative }
            relate pregnant(present)
            relate excludes(moxifloxacin)
            ? contraindicated($X)
        "#;
        let lowered = compile(src).unwrap();
        let dag = enumerate_all(&lowered.queries[0], &lowered.kb);
        assert_eq!(dag.proofs.len(), 1);
    }

    #[test]
    fn entity_and_relation_define_kinds_parse_and_lower() {
        let src = r#"
            dictionary biochem {
                define disease : entity
                define enzyme : entity
                define deficient_in : relation from disease to enzyme
            }
        "#;
        let lowered = compile(src).unwrap();
        let kinds: Vec<&DefineKind> = lowered.dictionary.iter().map(|d| &d.kind).collect();
        assert!(kinds.iter().any(|k| matches!(k, DefineKind::Entity)));
        assert!(kinds
            .iter()
            .any(|k| matches!(k, DefineKind::Relation { from, to } if from == "disease" && to == "enzyme")));
    }

    #[test]
    fn repeated_query_variable_binds_consistently() {
        // same($A, $A) only matches an edge whose two args agree.
        let src = r#"
            relate same(x, x) trust authoritative
            relate same(x, y) trust authoritative
            ? same($A, $A)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(
            dag.proofs.len(),
            1,
            "only the (x, x) edge satisfies same($A, $A)"
        );
        assert_eq!(dag.proofs[0].bindings.walk_var(&v), core_atom("x"));
    }

    #[test]
    fn lowers_full_acs_rulebook_and_reproduces_adj36_posterior() {
        let src = r#"
            prior 0.10 for acs
              source "Pope JH et al., NEJM 1995;342(16):1163-70"

            contributes 1.5 from pmh(hypertension) to acs
              source "HEART Score; Six AJ et al., Neth Heart J 2008"
              trust empirical

            contributes 1.8 from pmh(smoker) to acs
              source "HEART Score; Six AJ et al., Neth Heart J 2008"
              trust empirical

            contributes 2.5 from symptom_quality(pressure_like) to acs
              source "Panju AA et al., JAMA 1998;280(14):1256-63"

            contributes 2.0 from associated_symptom(diaphoresis) to acs
              source "Panju AA et al., JAMA 1998"

            contributes 0.5 from vital_signs(within_normal_limits) to acs
              source "Panju AA et al., JAMA 1998"

            contributes 0.4 from denied(ecg_acute_st_changes) to acs
              source "Pope JH et al., NEJM 1995"

            interacts 1.3 when symptom_quality(pressure_like)
                           and associated_symptom(diaphoresis)
                           for acs
              source "[empirical] synergy"
              trust empirical

            observe pmh(hypertension)
            observe pmh(smoker)
            observe symptom_quality(pressure_like)
            observe associated_symptom(diaphoresis)
            observe vital_signs(within_normal_limits)
            observe denied(ecg_acute_st_changes)

            ? acs
        "#;
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.queries.len(), 1);
        let query = &lowered.queries[0];
        let result = search(query, &lowered.kb, SearchMode::LRAggregate);
        match result {
            SearchResult::LRAggregateResult { posterior, .. } => {
                assert!(
                    (posterior - 0.281).abs() < 0.005,
                    "expected ≈0.281, got {posterior}"
                );
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn duplicate_prior_is_rejected() {
        let src = r#"
            prior 0.10 for acs
            prior 0.20 for acs
        "#;
        let err = compile(src).unwrap_err();
        assert!(matches!(
            err,
            crate::CompileError::Lower(LowerError::DuplicatePrior { .. })
        ));
    }

    #[test]
    fn duplicate_source_annotation_is_rejected() {
        let src = r#"
            contributes 1.5 from pmh(htn) to acs
              source "first"
              source "second"
        "#;
        let err = compile(src).unwrap_err();
        assert!(matches!(
            err,
            crate::CompileError::Lower(LowerError::DuplicateAnnotation { name })
                if name == "source"
        ));
    }

    #[test]
    fn a_cited_clause_gets_no_default_annotation() {
        let src = r#"
            contributes 1.5 from x to y
              source "some paper"
        "#;
        let lowered = compile(src).unwrap();
        let contribs = lowered.kb.contributions_for(&core_atom("y"));
        assert_eq!(contribs.len(), 1);
        assert!(contribs[0].provenance.annotations.is_empty());
    }

    #[test]
    fn an_uncited_clause_has_an_empty_source_and_no_annotation() {
        let src = "contributes 1.5 from x to y";
        let lowered = compile(src).unwrap();
        let contribs = lowered.kb.contributions_for(&core_atom("y"));
        assert!(contribs[0].provenance.source.is_empty());
        assert!(contribs[0].provenance.annotations.is_empty());
    }

    #[test]
    fn cites_lowers_to_corroborations_in_order() {
        // ADJ-A9: `cites "<src>" locator "<loc>"` is repeatable and accumulates
        // onto the clause's Provenance::corroborations without disturbing the
        // primary source/locator/annotations.
        let src = r#"
            contributes 2.5 from neutrophilia to bacterial_meningitis
              source "Tunkel 2004"
              locator "IDSA §3.2"
              trust authoritative
              cites "van de Beek 2006" locator "https://nejm.org/a"
              cites "Brouwer 2010" locator "https://asm.org/b"
        "#;
        let lowered = compile(src).unwrap();
        let contribs = lowered
            .kb
            .contributions_for(&core_atom("bacterial_meningitis"));
        assert_eq!(contribs.len(), 1);
        let p = &contribs[0].provenance;
        // Primary citation untouched.
        assert_eq!(p.source, "Tunkel 2004");
        assert_eq!(p.locator.as_deref(), Some("IDSA §3.2"));
        assert_eq!(
            p.annotations.get("trust").map(String::as_str),
            Some("authoritative")
        );
        // Corroborations accumulate in source order, each with its locator.
        assert_eq!(p.corroborations.len(), 2);
        assert_eq!(p.corroborations[0].source, "van de Beek 2006");
        assert_eq!(p.corroborations[0].locator, "https://nejm.org/a");
        assert_eq!(p.corroborations[1].source, "Brouwer 2010");
        assert_eq!(p.corroborations[1].locator, "https://asm.org/b");
    }

    #[test]
    fn cites_repeats_freely_unlike_at_most_once_source() {
        // A clause with NO corroborations still lowers (the common case).
        let plain = compile("contributes 1.5 from x to y\n  source \"p\"").unwrap();
        assert!(plain.kb.contributions_for(&core_atom("y"))[0]
            .provenance
            .corroborations
            .is_empty());
        // But a SECOND `source` is still rejected — only `cites` repeats.
        let err = compile("prior 0.1 for y\n  source \"a\"\n  source \"b\"").unwrap_err();
        assert!(matches!(
            err,
            crate::CompileError::Lower(LowerError::DuplicateAnnotation { name })
                if name == "source"
        ));
    }

    #[test]
    fn observe_without_query_still_compiles() {
        let src = "observe pmh(hypertension)";
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.queries.len(), 0);
    }

    #[test]
    fn uncertain_statement_produces_voi_report_on_aggregation() {
        // The ACS rulebook with a `uncertain {…}` clause for the
        // precipitator, no precipitator observation. The aggregator
        // should return a VOI report listing the three candidate
        // values and the maximum log-odds swing knowing one of
        // them would produce.
        let src = r#"
            prior 0.10 for acs

            contributes 1.5 from pmh(hypertension) to acs
            contributes 2.5 from precipitator(exertional) to acs
            contributes 0.6 from precipitator(rest) to acs
            contributes 0.8 from precipitator(positional) to acs

            observe pmh(hypertension)

            uncertain { precipitator(exertional),
                        precipitator(rest),
                        precipitator(positional) } for acs
              source "patient did not specify"

            ? acs
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let result = search(query, &lowered.kb, SearchMode::LRAggregate);
        match result {
            SearchResult::LRAggregateResult { uncertainties, .. } => {
                assert_eq!(uncertainties.len(), 1);
                let report = &uncertainties[0];
                assert_eq!(report.domain.len(), 3);
                // VOI = ln(2.5) - ln(0.6) ≈ 1.4271
                assert!(
                    (report.voi_logit_range - (2.5_f64.ln() - 0.6_f64.ln())).abs() < 1e-9,
                    "got VOI {}",
                    report.voi_logit_range
                );
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn negative_contributes_lr_is_a_clean_error_not_a_panic() {
        // Regression: a malformed rulebook must not panic the process.
        // `contributes -5 ...` would hit the engine's `assert!(lr > 0.0)`.
        for src in [
            "contributes -5 from x to y",
            "contributes 0 from x to y",
            "interacts -1 when a and b for y",
        ] {
            let err = compile(src).unwrap_err();
            assert!(
                matches!(
                    err,
                    crate::CompileError::Lower(LowerError::InvalidLikelihoodRatio { .. })
                ),
                "expected InvalidLikelihoodRatio for {src:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn out_of_range_prior_is_a_clean_error_not_a_panic() {
        for src in ["prior 2 for x", "prior 0 for x", "prior -0.5 for x"] {
            let err = compile(src).unwrap_err();
            assert!(
                matches!(
                    err,
                    crate::CompileError::Lower(LowerError::InvalidProbability { .. })
                ),
                "expected InvalidProbability for {src:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn large_magnitude_literal_is_stored_exactly_not_rejected() {
        // Before NX-2, `1e400` overflowed `f64` to +inf and was rejected at parse. Now it is a
        // perfectly good exact decimal (`10^400`) preserved with every digit — the whole point of
        // the exact-numbers arc is that a written magnitude is stored as written, not truncated
        // (or, here, saturated to inf) the instant it is parsed. The lossy `f64` view appears only
        // if something later asks for one.
        let src = r#"
            observe gross_income(1e400)
            ? gross_income($V)
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let v = query_var(query);
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(dag.proofs.len(), 1);
        assert_eq!(
            dag.proofs[0].bindings.walk_var(&v),
            CoreTerm::Num(CoreNumber::Exact(
                bignum_core::BigDecimal::from_str("1e400").unwrap()
            ))
        );
    }

    #[test]
    fn predicate_gated_contribution_fires_end_to_end() {
        // A DETERMINISTIC rule as a saturating LR: "income at/above the
        // filing threshold ⇒ required to file." The model authored the
        // rulebook; the comparison runs in the engine at decision time.
        let src = r#"
            prior 0.10 for required_to_file
            contributes 1000000 from gross_income >= 14600 to required_to_file
              source "IRS Pub 501 (2024), filing threshold single < 65"
              trust authoritative
            observe gross_income(18000)
            ? required_to_file
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        let result = search(query, &lowered.kb, SearchMode::LRAggregate);
        match result {
            SearchResult::LRAggregateResult { posterior, dag, .. } => {
                assert!(posterior > 0.9999, "should saturate, got {posterior}");
                // The proof carries the literal comparison that fired.
                let fired = dag.proofs[0].steps.iter().any(|s| {
                    matches!(
                        s.origin,
                        logic_engine::DerivationOrigin::FromPredicateContribution { .. }
                    )
                });
                assert!(fired, "expected a predicate-contribution step");
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn predicate_fires_over_typed_value_literal_end_to_end() {
        // Step 2: typed value literals. `quantity(18000, usd)` already
        // parses as a nested compound under the predicate grammar; the
        // engine reads its leading magnitude (18000) for the predicate
        // while the `usd` unit travels with the fact. No grammar change.
        let src = r#"
            prior 0.10 for required_to_file
            contributes 1000000 from gross_income >= 14600 to required_to_file
              source "IRS Pub 501 (2024)" trust authoritative
            observe gross_income(quantity(18000, usd))
            ? required_to_file
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        match search(query, &lowered.kb, SearchMode::LRAggregate) {
            SearchResult::LRAggregateResult { posterior, .. } => {
                assert!(posterior > 0.9999, "should saturate, got {posterior}");
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn predicate_below_threshold_stays_at_prior() {
        let src = r#"
            prior 0.10 for required_to_file
            contributes 1000000 from gross_income >= 14600 to required_to_file
            observe gross_income(9000)
            ? required_to_file
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        match search(query, &lowered.kb, SearchMode::LRAggregate) {
            SearchResult::LRAggregateResult { posterior, .. } => {
                assert!((posterior - 0.10).abs() < 1e-9, "got {posterior}");
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn locator_annotation_is_carried_through() {
        let src = r#"
            contributes 1.5 from x to y
              source "guideline"
              locator "§3.2"
        "#;
        let lowered = compile(src).unwrap();
        let contribs = lowered.kb.contributions_for(&core_atom("y"));
        assert_eq!(contribs[0].provenance.locator.as_deref(), Some("§3.2"));
    }

    // ---- `let` + arithmetic (ADJ expansion step 3b) ----

    #[test]
    fn let_arithmetic_computes_a_ratio_with_a_cited_tree() {
        let src = r#"
            observe csf_glucose(quantity(40, mg_dl))
            observe serum_glucose(quantity(100, mg_dl))
            let csf_ratio = csf_glucose / serum_glucose
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered
            .kb
            .derived_for("csf_ratio")
            .expect("csf_ratio should be bound");
        assert!((d.value - 0.4).abs() < 1e-12, "got {}", d.value);
    }

    #[test]
    fn let_derived_value_fires_a_predicate_end_to_end() {
        // The whole point: a predicate fires over a COMPUTED value exactly
        // as over an observed one. Low CSF:serum ratio ⇒ bacterial.
        let src = r#"
            prior 0.30 for bacterial
            observe csf_glucose(40)
            observe serum_glucose(100)
            let csf_ratio = csf_glucose / serum_glucose
            contributes 1000000 from csf_ratio <= 0.5 to bacterial
              source "Spanos 1989" trust authoritative
            ? bacterial
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        match search(query, &lowered.kb, SearchMode::LRAggregate) {
            SearchResult::LRAggregateResult { posterior, .. } => {
                assert!(
                    posterior > 0.9999,
                    "predicate over derived value should fire; got {posterior}"
                );
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn predicate_rhs_expression_fires_over_fraction_result() {
        let d = crate::compile_and_decide(
            r#"let answer = 1 / 10 + 2 / 10
prior 0.10 for opt_a
contributes 1000000 from answer == 3 / 10 to opt_a
? opt_a
"#,
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn let_sum_aggregates_repeated_observations() {
        let src = r#"
            observe line_item(12000)
            observe line_item(6000)
            observe line_item(2000)
            let total = sum(line_item)
        "#;
        let lowered = compile(src).unwrap();
        assert!((lowered.kb.derived_for("total").unwrap().value - 20000.0).abs() < 1e-9);
    }

    #[test]
    fn let_respects_operator_precedence_and_parens() {
        // a + b * c  ==  a + (b*c);  (a + b) * c  forces the other grouping.
        let src = r#"
            observe a(2)
            observe b(3)
            observe c(4)
            let unparen = a + b * c
            let paren = (a + b) * c
        "#;
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.kb.derived_for("unparen").unwrap().value, 14.0); // 2 + 12
        assert_eq!(lowered.kb.derived_for("paren").unwrap().value, 20.0); //  5 * 4
    }

    #[test]
    fn let_can_reference_an_earlier_let() {
        let src = r#"
            observe a(3)
            observe b(4)
            let s = a + b
            let d = s * 2
        "#;
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.kb.derived_for("d").unwrap().value, 14.0);
    }

    #[test]
    fn let_over_unknown_slot_is_a_clean_error() {
        let err = compile("let x = nope / 2").unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::ComputationFailed { .. })
            ),
            "got {err:?}"
        );
    }

    // ---- constraint sublanguage (ADJ constraints track B1) ----

    #[test]
    fn symbol_constrain_solve_check_build_a_constraint_system() {
        // A small eligibility set: premium is unknown, bounded above by 2000
        // and below by the observed base_rate; solve for it.
        let src = r#"
            symbol premium : money(usd)
            symbol months  : scalar
            observe base_rate(1200)
            constrain premium <= 2000
            constrain premium >= base_rate
            constrain months >= 6
            solve for { premium, months }
        "#;
        let lowered = compile(src).unwrap();
        let cs = &lowered.constraints;
        assert!(!cs.is_empty());
        assert_eq!(cs.symbols.len(), 2);
        assert_eq!(cs.symbols[0].0, "premium");
        assert!(matches!(
            &cs.symbols[0].1,
            core_compound_money if format!("{core_compound_money:?}").contains("money")
        ));
        assert_eq!(cs.symbols[1].0, "months");
        assert_eq!(cs.constraints.len(), 3);
        assert_eq!(cs.constraints[0].op, crate::ast::RelOp::Le);
        assert_eq!(cs.constraints[1].op, crate::ast::RelOp::Ge);
        assert_eq!(
            cs.solve_for,
            vec!["premium".to_string(), "months".to_string()]
        );
        assert!(!cs.check);
    }

    #[test]
    fn check_sets_the_feasibility_flag() {
        let lowered = compile("constrain x >= 1\ncheck").unwrap();
        assert!(lowered.constraints.check);
        assert_eq!(lowered.constraints.constraints.len(), 1);
    }

    // ---- dictionary + define (MYCIN-2026 M1) ----

    #[test]
    fn a_dictionary_compiles_and_defined_terms_are_accepted() {
        let src = "dictionary v {\n\
                   define dx : hypothesis surface \"the diagnosis\"\n\
                   define f : finding values [a, b] surface \"finding f\"\n\
                   }\n\
                   prior 0.10 for dx\n  source \"x\" trust empirical\n\
                   contributes 2 from f(a) to dx\n  source \"y\" trust empirical\n\
                   observe f(a)\n? dx\n";
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.dictionary.len(), 2);
        // surface forms are captured
        let f = lowered.dictionary.iter().find(|d| d.name == "f").unwrap();
        assert_eq!(f.surfaces, vec!["finding f".to_string()]);
        assert!(
            matches!(&f.kind, crate::ast::DefineKind::Finding { values } if values == &["a", "b"])
        );
    }

    #[test]
    fn a_bare_define_outside_a_block_also_registers() {
        let lowered = compile("define dx : hypothesis\n? dx\n").unwrap();
        assert_eq!(lowered.dictionary.len(), 1);
    }

    #[test]
    fn a_valid_pinned_quote_lowers_to_a_verbatim_span_and_snapshot() {
        // RS-4 PR-D4a: quote/at/snapshot populates Provenance.quote + .snapshot.
        let hex = "0".repeat(64);
        let src = format!(
            "relate inhibits(aspirin, cyclooxygenase)\n    \
             quote \"Aspirin inhibits cyclooxygenase\" at 7 snapshot \"{hex}\"\n    \
             source \"ref\"\n? inhibits(aspirin, $X)\n"
        );
        let lowered = compile(&src).unwrap();
        let query = &lowered.queries[0];
        let dag = enumerate_all(query, &lowered.kb);
        assert_eq!(dag.proofs.len(), 1, "the relate fact matches the query");
        let fid = dag.proofs[0].via_facts[0];
        let prov = &lowered.kb.fact(fid).expect("relate fact exists").provenance;
        assert_eq!(
            prov.quote.text(),
            Some("Aspirin inhibits cyclooxygenase"),
            "the verbatim span is carried through"
        );
        assert!(prov.snapshot.is_some(), "and the snapshot hash is pinned");
    }

    #[test]
    fn quote_pin_helper_accepts_a_well_formed_pin() {
        let hex = "0".repeat(64);
        let out = apply_quote_pin(&Provenance::unattributed(), "amp", 3, &hex).unwrap();
        assert!(!out.quote.is_unmigrated());
    }

    #[test]
    fn quote_pin_helper_rejects_malformed_pins() {
        let base = Provenance::unattributed();
        for bad in [
            String::from("nothex"),
            "0".repeat(63),
            "0".repeat(65),
            String::new(),
        ] {
            assert!(
                apply_quote_pin(&base, "amp", 0, &bad).is_err(),
                "must refuse snapshot {bad:?}"
            );
        }
        let hex = "0".repeat(64);
        for bad_text in ["", "   ", "\n\t "] {
            assert!(
                apply_quote_pin(&base, bad_text, 0, &hex).is_err(),
                "must refuse text {bad_text:?}"
            );
        }
    }

    #[test]
    fn quote_pin_helper_normalizes_case_and_whitespace_like_from_hex() {
        // Documents current behavior, not endorsement: from_hex trims and
        // lowercases, so uppercase and padded snapshots are accepted while
        // the error text still says "lowercase". Reconcile as follow-up.
        let upper = "AB".repeat(32);
        assert!(apply_quote_pin(&Provenance::unattributed(), "amp", 0, &upper).is_ok());
        let padded = format!("  {}  ", "0".repeat(64));
        assert!(apply_quote_pin(&Provenance::unattributed(), "amp", 0, &padded).is_ok());
    }

    #[test]
    fn a_malformed_snapshot_hash_is_a_fail_closed_compile_error() {
        let src = "relate inhibits(a, b)\n    \
                   quote \"hi\" at 0 snapshot \"nothex\"\n    source \"ref\"\n? inhibits(a, $X)\n";
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::MalformedQuotePin { .. })
            ),
            "a non-SHA-256 snapshot must be a compile error, not a half-built pin: {err:?}"
        );
    }

    #[test]
    fn a_blank_quote_text_is_a_fail_closed_compile_error() {
        let hex = "0".repeat(64);
        let src = format!(
            "relate inhibits(a, b)\n    quote \"   \" at 0 snapshot \"{hex}\"\n    \
             source \"ref\"\n? inhibits(a, $X)\n"
        );
        let err = compile(&src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::MalformedQuotePin { .. })
            ),
            "a quote with no visible content cannot anchor anything: {err:?}"
        );
    }

    #[test]
    fn an_undefined_hypothesis_is_a_clean_error() {
        let err =
            compile("define f : finding values [a]\nobserve f(a)\n? undefined_dx\n").unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::UndefinedTerm { ref name, expected: "hypothesis" }) if name == "undefined_dx"),
            "{err:?}"
        );
    }

    #[test]
    fn an_undefined_finding_is_a_clean_error() {
        let err = compile("define dx : hypothesis\nobserve mystery(x)\n? dx\n").unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::UndefinedTerm { ref name, expected: "finding" }) if name == "mystery"),
            "{err:?}"
        );
    }

    #[test]
    fn a_scoped_relation_fact_needs_a_declared_predicate() {
        let source = "dictionary papers { define paper_claim : relation from section to claim }\n\
                      rulebook notes { use papers relate paper_cliam(section_one, first_claim) }\n\
                      use papers\n? paper_claim(section_one, $Claim)\n";
        let err = compile(source).unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::UndefinedTerm { ref name, expected: "relation" }) if name == "paper_cliam"),
            "{err:?}"
        );
        compile(&source.replace("paper_cliam", "paper_claim")).unwrap();
    }

    #[test]
    fn an_inherited_scope_checks_relation_facts() {
        let err = compile(
            "dictionary papers { define paper_claim : relation from section to claim }\n\
             use papers\nrulebook notes { relate paper_cliam(section_one, first_claim) }\n",
        )
        .unwrap_err();
        assert!(matches!(
            err,
            crate::CompileError::Lower(LowerError::UndefinedTerm {
                expected: "relation",
                ..
            })
        ));
    }

    #[test]
    fn legacy_vocabulary_scopes_allow_undeclared_relational_facts() {
        for source in [
            "dictionary v { define dx : hypothesis }\nuse v\nrelate local(a, b)\n",
            "dictionary v { define public_edge : relation from a to b }\nrelate local(a, b)\n",
        ] {
            compile(source).unwrap();
        }
    }

    #[test]
    fn a_value_outside_the_domain_is_rejected() {
        let err = compile(
            "dictionary v { define dx : hypothesis  define f : finding values [a, b] }\n\
             observe f(c)\n? dx\n",
        )
        .unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::ValueNotInDomain { ref functor, ref value, .. }) if functor == "f" && value == "c"),
            "{err:?}"
        );
    }

    #[test]
    fn no_dictionary_means_no_enforcement() {
        // Backward-compatible: a program with no `define` is unchecked.
        let lowered =
            compile("prior 0.10 for anything\n  source \"x\" trust empirical\n? anything\n")
                .unwrap();
        assert!(lowered.dictionary.is_empty());
    }

    // ---- rulebook + use (MYCIN-2026 M2) ----

    #[test]
    fn a_rulebook_lowers_its_clauses_into_the_kb_like_top_level() {
        // The `rulebook { … }` wrapper is metadata; its clauses populate the KB
        // exactly as if written at top level, so the query still decides.
        let src = "rulebook meningitis {\n\
                   prior 0.10 for bacterial\n  source \"x\" trust empirical\n\
                   contributes 3 from csf(low) to bacterial\n  source \"y\" trust empirical\n\
                   }\n\
                   observe csf(low)\n? bacterial\n";
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.queries.len(), 1);
        let d = crate::decide(&lowered);
        // one contribution fired over the prior → posterior above the 0.10 base.
        assert!(d.ranked[0].posterior > 0.10, "{d:?}");
    }

    #[test]
    fn a_rulebook_that_uses_a_dictionary_is_checked_against_it() {
        // Every term the rulebook names is defined in the `use`d dictionary.
        let src = "dictionary vocab {\n\
                   define bacterial : hypothesis\n\
                   define csf : finding values [low, normal]\n\
                   }\n\
                   rulebook meningitis {\n\
                   use vocab\n\
                   prior 0.10 for bacterial\n  source \"x\" trust empirical\n\
                   contributes 3 from csf(low) to bacterial\n  source \"y\" trust empirical\n\
                   }\n";
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.dictionary.len(), 2);
    }

    #[test]
    fn a_rulebook_naming_an_undefined_term_is_rejected() {
        // `meningococcal` is not in the `use`d dictionary → clean error, scoped
        // to the rulebook by its `use`.
        let src = "dictionary vocab {\n\
                   define bacterial : hypothesis\n\
                   define csf : finding values [low, normal]\n\
                   }\n\
                   rulebook meningitis {\n\
                   use vocab\n\
                   contributes 3 from csf(low) to meningococcal\n  source \"y\" trust empirical\n\
                   }\n";
        let err = compile(src).unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::UndefinedTerm { ref name, expected: "hypothesis" }) if name == "meningococcal"),
            "{err:?}"
        );
    }

    #[test]
    fn use_of_an_undeclared_dictionary_is_a_clean_error() {
        let src = "rulebook meningitis {\n\
                   use nonexistent\n\
                   prior 0.10 for bacterial\n  source \"x\" trust empirical\n\
                   }\n";
        let err = compile(src).unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::UndefinedDictionary { ref name }) if name == "nonexistent"),
            "{err:?}"
        );
    }

    #[test]
    fn a_rulebook_without_use_is_unchecked_even_when_a_dictionary_exists() {
        // A `use` elsewhere flips the program to M2 scoped mode; a rulebook that
        // declines to `use` is then unchecked — it may name terms the dictionary
        // never declared. (Backward-compatible "opt in to checking" semantics.)
        let src = "dictionary vocab { define bacterial : hypothesis }\n\
                   rulebook checked { use vocab\n prior 0.10 for bacterial\n  source \"a\" trust empirical\n }\n\
                   rulebook freeform {\n contributes 2 from whatever(x) to anything\n  source \"b\" trust empirical\n }\n";
        // Compiles despite `freeform` naming undefined terms, because it has no `use`.
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.dictionary.len(), 1);
    }

    #[test]
    fn a_nested_rulebook_is_rejected() {
        // Rulebooks are flat containers — nesting has no defined scoping
        // semantics and is refused cleanly (also bounds flatten recursion).
        let src = "rulebook outer {\n\
                   rulebook inner {\n\
                   prior 0.10 for bacterial\n  source \"x\" trust empirical\n\
                   }\n\
                   }\n? bacterial\n";
        let err = compile(src).unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::NestedRulebook { ref outer, ref inner }) if outer == "outer" && inner == "inner"),
            "{err:?}"
        );
    }

    #[test]
    fn a_top_level_use_scopes_the_top_level_clauses() {
        let src = "dictionary vocab { define bacterial : hypothesis  define csf : finding values [low] }\n\
                   use vocab\n\
                   contributes 3 from csf(low) to bacterial\n  source \"y\" trust empirical\n\
                   observe csf(low)\n? bacterial\n";
        let lowered = compile(src).unwrap();
        assert_eq!(lowered.queries.len(), 1);
    }

    #[test]
    fn a_top_level_use_rejects_an_undefined_top_level_term() {
        let src = "dictionary vocab { define bacterial : hypothesis }\n\
                   use vocab\n\
                   observe mystery(x)\n? bacterial\n";
        let err = compile(src).unwrap_err();
        assert!(
            matches!(err, crate::CompileError::Lower(LowerError::UndefinedTerm { ref name, expected: "finding" }) if name == "mystery"),
            "{err:?}"
        );
    }

    #[test]
    fn maximize_sets_an_lp_objective() {
        // `maximize` lowers to an Optimize objective kept as an unevaluated
        // ComputeExpr (it mentions the symbols the LP solver assigns).
        let lowered = compile("symbol x : scalar\nconstrain x <= 5\nmaximize x + 1").unwrap();
        let cs = &lowered.constraints;
        assert!(!cs.is_empty());
        let (dir, obj) = cs.objective.as_ref().expect("an objective");
        assert_eq!(*dir, crate::ast::OptDir::Maximize);
        // x + 1 is a Bin(Add, Ref(x), Lit(1)) — unevaluated.
        assert!(format!("{obj:?}").contains("Add"), "{obj:?}");
    }

    #[test]
    fn minimize_sets_the_direction() {
        let lowered = compile("symbol x : scalar\nconstrain x >= 3\nminimize x").unwrap();
        let (dir, _) = lowered
            .constraints
            .objective
            .as_ref()
            .expect("an objective");
        assert_eq!(*dir, crate::ast::OptDir::Minimize);
    }

    #[test]
    fn constraint_operands_lower_to_unevaluated_compute_exprs() {
        // `constrain total = a + b * c` — the rhs stays a ComputeExpr tree
        // (not evaluated; it mentions symbols the solver will assign).
        let lowered = compile("constrain total = a + b * 2").unwrap();
        let c = &lowered.constraints.constraints[0];
        assert_eq!(c.op, crate::ast::RelOp::Eq);
        assert!(matches!(c.lhs, logic_engine::ComputeExpr::Ref(_)));
        // rhs is a + (b * 2): an Add whose right operand is a Mul.
        assert!(matches!(
            c.rhs,
            logic_engine::ComputeExpr::Bin(logic_engine::ComputeOp::Add, _, _)
        ));
    }

    #[test]
    fn native_latex_expr_computes_inside_let() {
        let d = crate::compile_and_decide(
            r#"let answer = latex "$5 \times 12$"
prior 0.10 for correct
contributes 1000000 from answer == 60 to correct
? correct
"#,
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    // --- AsciiMath: a SECOND math frontend on the same neutral pipeline (PFE01) ---
    // These prove that `asciimath "..."` reaches the identical `MathExpr -> ExprAst`
    // lowering the `latex "..."` surface uses: the ONLY difference is which
    // MathFrontend parses the string. So the whole arithmetic subset computes
    // through `compile_and_decide` for free, with no new lowering or engine op.

    #[test]
    fn native_asciimath_expr_computes_inside_let() {
        // `(3+4)*2` = 14. AsciiMath `*` is the same Mul the LaTeX `\times`/`\cdot`
        // lowered to, so the engine derives the same scalar.
        let d = crate::compile_and_decide(
            "let answer = asciimath \"(3+4)*2\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 14 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_asciimath_fraction_reuses_the_latex_frac_lowering() {
        // AsciiMath `(3+4)/2` parses to the SAME `MathExpr::Frac` that LaTeX
        // `\frac{3+4}{2}` produces, so it flows through the identical lowering and
        // computes 7/2 = 3.5 — the clearest demonstration that the second frontend
        // is consumed for free by the existing neutral-tree path.
        let d = crate::compile_and_decide(
            "let answer = asciimath \"(3+4)/2\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3.5 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_asciimath_observed_symbol_binds() {
        // An observed slot referenced from inside an AsciiMath expression binds
        // exactly as it does for LaTeX: with x=2 observed, `x*x` = 4.
        let d = crate::compile_and_decide(
            "observe x(2)\n\
             let answer = asciimath \"x*x\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    // --- MathML: a THIRD math frontend on the same neutral pipeline (PFE01) ---
    // Same proof again for presentation MathML: the ONLY difference from `latex`/
    // `asciimath` is which MathFrontend parses the string; the neutral MathExpr
    // flows through the identical lowering, so it computes for free.

    #[test]
    fn native_mathml_fraction_reuses_the_latex_frac_lowering() {
        // `<mfrac><mn>7</mn><mn>2</mn></mfrac>` parses to the SAME `MathExpr::Frac`
        // that LaTeX `\frac{7}{2}` and AsciiMath `7/2` produce, so it computes 3.5.
        let d = crate::compile_and_decide(
            "let answer = mathml \"<mfrac><mn>7</mn><mn>2</mn></mfrac>\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3.5 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_mathml_sum_computes_inside_let() {
        // `<mn>3</mn><mo>+</mo><mn>4</mn>` = 7 — the `<mo>+</mo>` operator lowers to
        // the same Add the LaTeX/AsciiMath `+` did.
        let d = crate::compile_and_decide(
            "let answer = mathml \"<mn>3</mn><mo>+</mo><mn>4</mn>\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 7 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_mathml_observed_symbol_binds() {
        // An observed slot referenced from inside a MathML expression binds
        // exactly as for LaTeX/AsciiMath: with x=2 observed,
        // `<mi>x</mi><mo>*</mo><mi>x</mi>` = 4.
        let d = crate::compile_and_decide(
            "observe x(2)\n\
             let answer = mathml \"<mi>x</mi><mo>*</mo><mi>x</mi>\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    // --- Unicode-math: a FOURTH math frontend — PFE01 quartet complete ---
    // Raw Unicode glyphs (÷, ×) parse to the SAME neutral MathExpr the other three
    // surfaces produce, flowing through the identical lowering; the ONLY difference
    // is which MathFrontend parses the string.

    #[test]
    fn native_unicodemath_division_computes_inside_let() {
        // `(3+4) ÷ 2` — the Unicode division sign lowers to the same division as
        // LaTeX `\div` / AsciiMath+MathML `/`, so it computes 7/2 = 3.5.
        let d = crate::compile_and_decide(
            "let answer = unicodemath \"(3+4) ÷ 2\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3.5 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_unicodemath_times_computes_inside_let() {
        // `3 × 4` — the Unicode multiplication sign is the same Mul the other
        // frontends' `*`/`×`/`\times` lowered to: = 12.
        let d = crate::compile_and_decide(
            "let answer = unicodemath \"3 × 4\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 12 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_unicodemath_observed_symbol_binds() {
        // An observed slot referenced from inside a Unicode-math expression binds
        // exactly as for the sibling surfaces: with x=2 observed, `x × x` = 4.
        let d = crate::compile_and_decide(
            "observe x(2)\n\
             let answer = unicodemath \"x × x\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_relation_lowers_to_constraint() {
        let lowered =
            compile("symbol x : scalar\nconstrain latex \"$x^2 = 4$\"\nsolve for { x }\n").unwrap();
        let c = &lowered.constraints.constraints[0];
        assert_eq!(c.op, crate::ast::RelOp::Eq);
        // `x^2` now lowers to a single native power node (ComputeOp::Pow), not the
        // old `x*x` expansion; the constraint solver's polynomial path still reads
        // it as a quadratic (see adj-constraint-solver `poly_of`).
        assert!(matches!(
            c.lhs,
            logic_engine::ComputeExpr::Bin(logic_engine::ComputeOp::Pow, _, _)
        ));
    }

    #[test]
    fn native_asciimath_relation_lowers_to_constraint() {
        // `constrain asciimath "x^2 = 4"` lowers through the SAME path as
        // `constrain latex`: the AsciiMath frontend yields MathExpr::Rel(Eq, ..),
        // the operator lowers via lower_latex_relop, and both sides via
        // latex_math_to_expr_ast — so `x^2` becomes the same single ComputeOp::Pow
        // node the LaTeX surface produces (proving the two constraint surfaces are
        // one code path with the frontend swapped).
        let lowered =
            compile("symbol x : scalar\nconstrain asciimath \"x^2 = 4\"\nsolve for { x }\n")
                .unwrap();
        let c = &lowered.constraints.constraints[0];
        assert_eq!(c.op, crate::ast::RelOp::Eq);
        assert!(matches!(
            c.lhs,
            logic_engine::ComputeExpr::Bin(logic_engine::ComputeOp::Pow, _, _)
        ));
    }

    #[test]
    fn native_asciimath_inequality_relation_lowers() {
        // A non-equality AsciiMath relation (`a <= b`) lowers to the matching
        // engine RelOp, confirming lower_latex_relop is reused verbatim — the
        // AsciiMath surface is not limited to equalities.
        let lowered = compile(
            "symbol a : scalar\nsymbol b : scalar\nconstrain asciimath \"a <= b\"\ncheck\n",
        )
        .unwrap();
        let c = &lowered.constraints.constraints[0];
        assert_eq!(c.op, crate::ast::RelOp::Le);
    }

    #[test]
    fn native_latex_power_computes_as_one_node_without_the_old_cap() {
        // `x^{10}` used to be rejected (expansion capped at exponent 8); it now
        // lowers to a single ComputeOp::Pow node and computes: 2^10 = 1024.
        // (A single-letter symbol — LaTeX math reads `base` as b·a·s·e.)
        let d = crate::compile_and_decide(
            "observe x(2)\n\
             let answer = latex \"$x^{10}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1024 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_symbolic_exponent_binds() {
        // `x^y` — a SYMBOLIC exponent now lowers (base AND exponent are general
        // expressions): with x=2, y=3 observed, `x^y` = 2^3 = 8. Previously the
        // adapter required a non-negative integer literal exponent and rejected
        // `x^y`; the engine's ComputeOp::Pow evaluates the exponent at run time.
        let sy = crate::compile_and_decide(
            "observe x(2)\n\
             observe y(3)\n\
             let answer = latex \"$x^y$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 8 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(sy.ranked[0].posterior > 0.99, "{sy:?}");
        // A COMPUTED exponent: `x^{a+b}` with x=2, a=1, b=2 → 2^3 = 8.
        let comp = crate::compile_and_decide(
            "observe x(2)\n\
             observe a(1)\n\
             observe b(2)\n\
             let answer = latex \"$x^{a+b}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 8 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(comp.ranked[0].posterior > 0.99, "{comp:?}");
    }

    #[test]
    fn native_latex_square_root_computes() {
        // `\sqrt{9}` lowers to `9 ^ 0.5` (reusing ComputeOp::Pow) and computes 3
        // for a dimensionless base.
        let d = crate::compile_and_decide(
            "let answer = latex \"$\\sqrt{9}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_square_root_of_an_observed_scalar_computes() {
        // `\sqrt{x}` over an observed dimensionless value: √16 = 4.
        let d = crate::compile_and_decide(
            "observe x(16)\n\
             let answer = latex \"$\\sqrt{x}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_cube_root_computes() {
        // `\sqrt[3]{27}` lowers to `27 ^ (1/3)` (reusing ComputeOp::Pow) and
        // computes 3 for a dimensionless base — the nth-root slice on top of the
        // square root: a degree present emits the reciprocal exponent `1/n`.
        let d = crate::compile_and_decide(
            "let answer = latex \"$\\sqrt[3]{27}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_fourth_root_of_an_observed_scalar_computes() {
        // `\sqrt[4]{x}` over an observed dimensionless value: the fourth root of
        // 16 is 2 (16 ^ (1/4) = 2).
        let d = crate::compile_and_decide(
            "observe x(16)\n\
             let answer = latex \"$\\sqrt[4]{x}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 2 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_absolute_value_of_a_negative_difference_computes() {
        // `|a - b|` with a < b is a negative difference; the absolute value flips
        // it positive. `|3 - 10| = 7`, computed on the native ComputeOp::Abs —
        // previously the `|…|` bars were silently dropped and it computed `-7`.
        let d = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(10)\n\
             let answer = latex \"$\\left|a - b\\right|$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 7 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_absolute_value_of_a_positive_value_is_unchanged() {
        // `|x|` of an already-positive value returns it unchanged: `|5| = 5`.
        let d = crate::compile_and_decide(
            "observe x(5)\n\
             let answer = latex \"$\\left|x\\right|$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 5 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_floor_rounds_a_quotient_down() {
        // `⌊a / b⌋` with a=7, b=2 is ⌊3.5⌋ = 3 (the greatest integer ≤ 3.5),
        // computed on the native ComputeOp::Floor — the `\lfloor…\rfloor` fence
        // is honoured, not silently dropped to the bare quotient 3.5.
        let d = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\left\\lfloor a / b\\right\\rfloor$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_ceiling_rounds_a_quotient_up() {
        // `⌈a / b⌉` with a=7, b=2 is ⌈3.5⌉ = 4 (the least integer ≥ 3.5),
        // computed on the native ComputeOp::Ceil via the `\lceil…\rceil` fence.
        let d = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\left\\lceil a / b\\right\\rceil$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_nearest_integer_fence_rounds_a_quotient() {
        // The asymmetric nearest-integer fence `⌊a / b⌉` = `\left\lfloor…\right\rceil`
        // (floor-left, ceil-right) rounds to the nearest integer, ties away from
        // zero: ⌊7/2⌉ = ⌊3.5⌉ = 4, computed on the native ComputeOp::Round — NOT the
        // floor 3 (that would be `\rfloor`), so the asymmetric delimiters matter.
        let d = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\left\\lfloor a / b\\right\\rceil$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_trunc_drops_a_positive_fraction_toward_zero() {
        // `\operatorname{trunc}(a / b)` with a=7, b=2 is trunc(3.5) = 3, computed on
        // the native ComputeOp::Trunc via the operator-name juxtaposition path
        // (`Bin(Mul, Text("trunc"), (a / b))`) — NOT silently dropped to the bare
        // quotient 3.5.
        let d = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\operatorname{trunc}(a / b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_trunc_of_a_negative_quotient_goes_toward_zero_not_down() {
        // trunc(−7/2) = −3 (toward zero), the whole distinction from floor, which
        // would give −4 (toward −∞). Confirms the operator-name path reaches
        // ComputeOp::Trunc and not ComputeOp::Floor.
        let d = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\operatorname{trunc}((0 - a) / b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == -3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_bmod_computes_the_remainder() {
        // `a \bmod b` with a=7, b=3 is 7 mod 3 = 1, computed on the native
        // ComputeOp::Mod via the operator-name-juxtaposition path: `\bmod` has no
        // operator-table entry, so it lowers to Symbol("bmod") inside the implicit
        // multiplication `Bin(Mul, Bin(Mul, a, bmod), b)`, which the adapter
        // recognises as `a mod b` — NOT the bare product `a * bmod * b`.
        let d = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(3)\n\
             let answer = latex \"$a \\bmod b$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_pmod_matches_bmod_and_carries_the_dividend_sign() {
        // `a \pmod{b}` computes the same remainder as `\bmod` (a=7, b=3 → 1); and a
        // negative dividend keeps its sign — `(0 − a) \bmod b` = −7 mod 3 = −1 (Rust
        // `%`), the whole point of ComputeOp::Mod versus a Euclidean/floored modulo
        // (which would give +2).
        let p = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(3)\n\
             let answer = latex \"$a \\pmod{b}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(p.ranked[0].posterior > 0.99, "{p:?}");
        let neg = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(3)\n\
             let answer = latex \"$(0 - a) \\bmod b$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == -1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(neg.ranked[0].posterior > 0.99, "{neg:?}");
    }

    #[test]
    fn native_latex_sgn_computes_the_sign() {
        // `\operatorname{sgn}(x)` with x=5 is +1; with x=−5 (written 0−x) is −1 — the
        // native ComputeOp::Sign via the operator-name-juxtaposition path
        // (`Bin(Mul, Text("sgn"), (x))`), the same shape as `\operatorname{trunc}`.
        let pos = crate::compile_and_decide(
            "observe x(5)\n\
             let answer = latex \"$\\operatorname{sgn}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(pos.ranked[0].posterior > 0.99, "{pos:?}");
        let neg = crate::compile_and_decide(
            "observe x(5)\n\
             let answer = latex \"$\\operatorname{sgn}(0 - x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == -1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(neg.ranked[0].posterior > 0.99, "{neg:?}");
    }

    #[test]
    fn native_latex_sgn_of_a_net_difference_gives_the_direction() {
        // `\operatorname{sgn}(a - b)` with a=3, b=8 is sgn(−5) = −1 — the sign of a net
        // quantity, computed as a single node. Confirms the adapter passes the inner
        // difference through to ComputeOp::Sign (which returns a dimensionless ±1).
        let d = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(8)\n\
             let answer = latex \"$\\operatorname{sgn}(a - b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == -1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_operatorname_floor_ceil_round_word_spellings() {
        // The word-spelled roundings reach the SAME ComputeOps as their Unicode-bracket
        // twins (`⌊⌋`/`⌈⌉`/`⌊⌉`). `\operatorname{…}` is a TEXT command, so each parses as
        // the operator-name juxtaposition `Bin(Mul, Text(name), (arg))` — the same shape as
        // `\operatorname{trunc}`/`\operatorname{sgn}` — which the adapter now intercepts.
        // Values chosen so the answer is unambiguous under any half-rounding convention:
        //   floor(7/2) = floor(3.5) = 3,  ceil(7/2) = ceil(3.5) = 4,  round(9/4) = round(2.25) = 2.
        let floor = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\operatorname{floor}(a / b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(floor.ranked[0].posterior > 0.99, "{floor:?}");
        let ceil = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(2)\n\
             let answer = latex \"$\\operatorname{ceil}(a / b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 4 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(ceil.ranked[0].posterior > 0.99, "{ceil:?}");
        let round = crate::compile_and_decide(
            "observe a(9)\n\
             observe b(4)\n\
             let answer = latex \"$\\operatorname{round}(a / b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 2 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(round.ranked[0].posterior > 0.99, "{round:?}");
    }

    #[test]
    fn native_latex_exp_of_ln_round_trips() {
        // `\exp(\ln(x))` with x=5 returns 5, computed on the native transcendental
        // ComputeOp::Exp/Ln via the `MathExpr::Call` → `ExprAst::Call` path. A
        // dimensionless observed value is required (a transcendental of a pure
        // number). The contribution fires only if the round-trip lands on 5.
        let d = crate::compile_and_decide(
            "observe x(5)\n\
             let answer = latex \"$\\exp(\\ln(x))$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 5 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_cos_of_zero_is_one() {
        // `\cos(x)` with x=0 is 1 — a π-free anchor that the named-function call
        // lowers and the engine computes on ComputeOp::Cos.
        let d = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\cos(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(d.ranked[0].posterior > 0.99, "{d:?}");
    }

    #[test]
    fn native_latex_extended_trig_family_lowers() {
        // The rest of the trig family the latex frontend parses — hyperbolic
        // `\cosh(x)` (cosh 0 = 1) and inverse `\arctan(x)` (atan 0 = 0) — now lower
        // to the native ComputeOp::Cosh/Atan instead of erroring as unsupported.
        let cosh = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\cosh(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(cosh.ranked[0].posterior > 0.99, "{cosh:?}");
        let atan = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\arctan(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(atan.ranked[0].posterior > 0.99, "{atan:?}");
    }

    #[test]
    fn native_latex_binary_min_max_lower_to_native_ops() {
        // `\min(a, b)` / `\max(a, b)` — the first BINARY-Call lowering. The latex
        // frontend parses the argument as a two-element Sequence; the adapter now
        // lowers it to ComputeOp::Min2/Max2 instead of erroring as unsupported.
        let mn = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(8)\n\
             let answer = latex \"$\\min(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(mn.ranked[0].posterior > 0.99, "{mn:?}");
        let mx = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(8)\n\
             let answer = latex \"$\\max(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 8 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(mx.ranked[0].posterior > 0.99, "{mx:?}");
    }

    #[test]
    fn native_latex_min_with_one_argument_is_rejected() {
        // `\min(a)` (a single argument) has no fold — min/max/gcd/lcm need TWO or
        // more operands — so it is a clean, explicit error rather than a silent
        // mis-lowering. (Three-or-more args ARE now accepted; see the n-ary test.)
        let src = "observe a(3)\nlet answer = latex \"$\\min(a)$\"\n? answer\n";
        assert!(
            compile(src).is_err(),
            "one-arg min must be rejected: {src:?}"
        );
    }

    #[test]
    fn native_latex_nary_min_max_left_fold_over_three_or_more_args() {
        // `\min`/`\max`/`\gcd`/`\lcm` accept TWO OR MORE comma-separated operands and
        // left-fold into a chain of the associative binary op — min(a, b, c) =
        // min(min(a, b), c) — reusing ComputeOp::Min2/Max2/Gcd/Lcm, no n-ary engine op.
        // min(7, 3, 9, 2) = 2; max(7, 3, 9, 2) = 9.
        let mn = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(3)\n\
             observe c(9)\n\
             observe d(2)\n\
             let answer = latex \"$\\min(a, b, c, d)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 2 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(mn.ranked[0].posterior > 0.99, "{mn:?}");
        let mx = crate::compile_and_decide(
            "observe a(7)\n\
             observe b(3)\n\
             observe c(9)\n\
             observe d(2)\n\
             let answer = latex \"$\\max(a, b, c, d)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 9 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(mx.ranked[0].posterior > 0.99, "{mx:?}");
        // gcd(24, 36, 60) = 12 (three-arg gcd fold); lcm(2, 3, 4) = 12.
        let g = crate::compile_and_decide(
            "observe a(24)\n\
             observe b(36)\n\
             observe c(60)\n\
             let answer = latex \"$\\gcd(a, b, c)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 12 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(g.ranked[0].posterior > 0.99, "{g:?}");
        let l = crate::compile_and_decide(
            "observe a(2)\n\
             observe b(3)\n\
             observe c(4)\n\
             let answer = latex \"$\\lcm(a, b, c)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 12 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(l.ranked[0].posterior > 0.99, "{l:?}");
    }

    #[test]
    fn native_latex_binary_gcd_lcm_lower_to_native_ops() {
        // `\gcd(a, b)` / `\lcm(a, b)` reuse the binary-Call path (Call2) and lower
        // to ComputeOp::Gcd/Lcm. gcd(12, 18) = 6; lcm(4, 6) = 12.
        let g = crate::compile_and_decide(
            "observe a(12)\n\
             observe b(18)\n\
             let answer = latex \"$\\gcd(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 6 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(g.ranked[0].posterior > 0.99, "{g:?}");
        let l = crate::compile_and_decide(
            "observe a(4)\n\
             observe b(6)\n\
             let answer = latex \"$\\lcm(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 12 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(l.ranked[0].posterior > 0.99, "{l:?}");
    }

    #[test]
    fn native_latex_operatorname_nary_word_spellings() {
        // `\operatorname{min}(a, b)` / `\operatorname{max}` / `\operatorname{gcd}` /
        // `\operatorname{lcm}` — the operator-name spellings of the variadic binary
        // functions. `\operatorname{…}` is a TEXT command, so these parse as the
        // juxtaposition `Bin(Mul, Text("gcd"), (a, b))` rather than a `Call`; the adapter
        // recognises that shape and folds through the SAME `Call2` chain as the `\gcd(…)`
        // spelling, so a model that writes the operator name reaches the identical native
        // op. Two-arg: min(3, 8) = 3; max(3, 8) = 8.
        let mn = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(8)\n\
             let answer = latex \"$\\operatorname{min}(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(mn.ranked[0].posterior > 0.99, "{mn:?}");
        let mx = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(8)\n\
             let answer = latex \"$\\operatorname{max}(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 8 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(mx.ranked[0].posterior > 0.99, "{mx:?}");
        // Two-arg gcd/lcm: gcd(12, 18) = 6; lcm(4, 6) = 12.
        let g = crate::compile_and_decide(
            "observe a(12)\n\
             observe b(18)\n\
             let answer = latex \"$\\operatorname{gcd}(a, b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 6 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(g.ranked[0].posterior > 0.99, "{g:?}");
        // Three-or-more args left-fold identically to the `\gcd(…)` spelling:
        // lcm(2, 3, 4) = 12.
        let l = crate::compile_and_decide(
            "observe a(2)\n\
             observe b(3)\n\
             observe c(4)\n\
             let answer = latex \"$\\operatorname{lcm}(a, b, c)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 12 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(l.ranked[0].posterior > 0.99, "{l:?}");
    }

    #[test]
    fn native_latex_operatorname_min_with_one_argument_is_rejected() {
        // `\operatorname{min}(a)` — a single argument has no fold (min/max/gcd/lcm need
        // TWO or more operands), so it is a clean, explicit error via the SAME
        // `latex_nary_fold` guard the `\min(a)` spelling hits — never a silent
        // mis-lowering into a bare product.
        let src = "observe a(3)\nlet answer = latex \"$\\operatorname{min}(a)$\"\n? answer\n";
        assert!(
            compile(src).is_err(),
            "one-arg operatorname min must be rejected: {src:?}"
        );
    }

    #[test]
    fn native_latex_operatorname_unary_word_spellings() {
        // `\operatorname{abs}(x)` / `\operatorname{exp}(x)` / `\operatorname{log}(x)` /
        // `\operatorname{ln}(x)` — the operator-name spellings of single-argument unary
        // functions that already have a native op. `\operatorname{…}` is a TEXT command, so
        // these parse as the juxtaposition `Bin(Mul, Text("exp"), (x))` rather than a `Call`
        // (`\exp`) or a `Fenced` (`|x|`); the adapter recognises that shape and lowers to the
        // SAME node — `abs`→ExprAst::Abs, `exp`/`log`/`ln`→ExprAst::Call(NamedFn::…).
        // abs(a - b) with a=3, b=10 → 7 (dimension-preserving magnitude).
        let a = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(10)\n\
             let answer = latex \"$\\operatorname{abs}(a - b)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 7 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(a.ranked[0].posterior > 0.99, "{a:?}");
        // exp(ln(x)) round-trips to x — exercises BOTH the exp and ln operator-name arms in
        // one expression. x = 5 → 5.
        let e = crate::compile_and_decide(
            "observe x(5)\n\
             let answer = latex \"$\\operatorname{exp}(\\operatorname{ln}(x))$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 5 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(e.ranked[0].posterior > 0.99, "{e:?}");
        // log is base-10 (distinct from ln): log(1000) = 3.
        let l = crate::compile_and_decide(
            "observe x(1000)\n\
             let answer = latex \"$\\operatorname{log}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 3 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(l.ranked[0].posterior > 0.99, "{l:?}");
    }

    #[test]
    fn native_latex_operatorname_trig_family_word_spellings() {
        // `\operatorname{sin}(x)` / `\operatorname{cos}` / `\operatorname{arctan}` / … — the
        // operator-name spellings of the whole trig family. `\operatorname{…}` is a TEXT command,
        // so these parse as the juxtaposition `Bin(Mul, Text("sin"), (x))` rather than a `Call`
        // (`\sin`); the adapter recognises that shape via `operator_name_trig_fn` and lowers to the
        // SAME `ExprAst::Call(NamedFn::…)` the macro produces. Transcendental ⇒ Scalar→Scalar.
        // cos(x) with x = 0 → 1.
        let c = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\operatorname{cos}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(c.ranked[0].posterior > 0.99, "{c:?}");
        // sinh(x) with x = 0 → 0 (hyperbolic).
        let sh = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\operatorname{sinh}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(sh.ranked[0].posterior > 0.99, "{sh:?}");
        // The `arc…` alias resolves to the same inverse function: arctan(x) with x = 0 → 0.
        let at = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\operatorname{arctan}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(at.ranked[0].posterior > 0.99, "{at:?}");
    }

    #[test]
    fn native_latex_reciprocal_hyperbolic_functions_lower() {
        // `\coth`/`\sech`/`\csch` — the reciprocal hyperbolics. None is a frontend `Func`, so each
        // arrives as the operator-name juxtaposition `Bin(Mul, Symbol("coth"), (x))` (bare macro).
        // The adapter composes `1 / f(x)` from the hyperbolic NamedFn it is the reciprocal of:
        // coth = 1/tanh, sech = 1/cosh, csch = 1/sinh. Exact anchor: sech(0) = 1/cosh(0) = 1/1 = 1.
        let sech0 = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\sech(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(sech0.ranked[0].posterior > 0.99, "{sech0:?}");
        // coth(1) = 1/tanh(1) ≈ 1.3130352854993315 (matched within the engine's 1e-9 == tolerance).
        let coth1 = crate::compile_and_decide(
            "observe x(1)\n\
             let answer = latex \"$\\coth(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1.3130352854993315 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(coth1.ranked[0].posterior > 0.99, "{coth1:?}");
        // csch(1) = 1/sinh(1) ≈ 0.8509181282393216.
        let csch1 = crate::compile_and_decide(
            "observe x(1)\n\
             let answer = latex \"$\\csch(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0.8509181282393216 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(csch1.ranked[0].posterior > 0.99, "{csch1:?}");
        // The `\operatorname{sech}(x)` word spelling reaches the SAME composition (Text, not Symbol):
        // sech(1) = 1/cosh(1) ≈ 0.6480542736638855.
        let opsech = crate::compile_and_decide(
            "observe x(1)\n\
             let answer = latex \"$\\operatorname{sech}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0.6480542736638855 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(opsech.ranked[0].posterior > 0.99, "{opsech:?}");
    }

    #[test]
    fn native_latex_inverse_hyperbolic_functions_lower() {
        // `\operatorname{arsinh}`/`\operatorname{arcosh}`/`\operatorname{artanh}` — the inverse
        // (area) hyperbolics. None is a frontend `Func`, so each arrives as the operator-name
        // juxtaposition `Bin(Mul, Text("arsinh"), (x))` (or `Bin(Mul, Symbol("arsinh"), (x))` for the
        // bare macro). The adapter composes each from its logarithm identity using only `ln` + `^`,
        // so the results are the standard real branch. Exact anchor: arsinh(0) = ln(0 + √1) = 0.
        let arsinh0 = crate::compile_and_decide(
            "observe x(0)\n\
             let answer = latex \"$\\operatorname{arsinh}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(arsinh0.ranked[0].posterior > 0.99, "{arsinh0:?}");
        // arsinh(1) = ln(1 + √2) ≈ 0.8813735870195429 (matched within the engine's 1e-9 == tolerance).
        let arsinh1 = crate::compile_and_decide(
            "observe x(1)\n\
             let answer = latex \"$\\operatorname{arsinh}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0.8813735870195429 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(arsinh1.ranked[0].posterior > 0.99, "{arsinh1:?}");
        // arcosh(2) = ln(2 + √3) ≈ 1.3169578969248166.
        let arcosh2 = crate::compile_and_decide(
            "observe x(2)\n\
             let answer = latex \"$\\operatorname{arcosh}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1.3169578969248166 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(arcosh2.ranked[0].posterior > 0.99, "{arcosh2:?}");
        // artanh(0.5) = 0.5·ln(1.5/0.5) = 0.5·ln 3 ≈ 0.5493061443340549. The bare `\artanh` macro
        // reaches the SAME composition through a `Symbol` (not `Text`) name.
        let artanh = crate::compile_and_decide(
            "observe x(0.5)\n\
             let answer = latex \"$\\artanh(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0.5493061443340549 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(artanh.ranked[0].posterior > 0.99, "{artanh:?}");
        // The terse `asinh` spelling reaches the SAME `arsinh` composition: asinh(1) ≈ 0.8813735870195429.
        let asinh1 = crate::compile_and_decide(
            "observe x(1)\n\
             let answer = latex \"$\\operatorname{asinh}(x)$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 0.8813735870195429 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(asinh1.ranked[0].posterior > 0.99, "{asinh1:?}");
    }

    #[test]
    fn native_latex_accent_wrapped_operands_are_transparent() {
        // `\hat{x}` / `\bar{x}` / … — an accent is a notational decoration, not an operation. A
        // model that writes a statistics formula (`\hat{p}(1-\hat{p})`, `\bar{x} - \bar{y}`) means
        // the accented symbol to carry its operand's value; the adapter lowers `Accent` transparently
        // to its inner body. `\hat{a}(b - \hat{a})` with a=3, b=10 → 3*(10-3) = 21 (and the SAME `a`
        // appears accented twice, confirming the decoration is stripped everywhere).
        let h = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(10)\n\
             let answer = latex \"$\\hat{a}(b - \\hat{a})$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 21 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(h.ranked[0].posterior > 0.99, "{h:?}");
        // A different accent (`\bar`) over each operand of a sum: bar(x) + bar(y) with x=4, y=6 → 10.
        let b = crate::compile_and_decide(
            "observe x(4)\n\
             observe y(6)\n\
             let answer = latex \"$\\bar{x} + \\bar{y}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 10 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(b.ranked[0].posterior > 0.99, "{b:?}");
    }

    #[test]
    fn native_latex_overset_underset_are_transparent_to_base() {
        // `\overset{note}{base}` / `\underset{note}{base}` (and `\overbrace`/`\underbrace`) — an
        // over/under annotation is a notational decoration, not an operation; the value is the
        // base's. The adapter lowers Overset/Underset transparently to `base`, dropping the mark.
        // `\overset{\text{sum}}{a + b}` with a=3, b=4 → 7 (the annotation is discarded).
        let over = crate::compile_and_decide(
            "observe a(3)\n\
             observe b(4)\n\
             let answer = latex \"$\\overset{s}{a + b}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 7 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(over.ranked[0].posterior > 0.99, "{over:?}");
        // `\underbrace{a * b}` (an Underset with a brace mark) with a=6, b=7 → 42.
        let under = crate::compile_and_decide(
            "observe a(6)\n\
             observe b(7)\n\
             let answer = latex \"$\\underbrace{a * b}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 42 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(under.ranked[0].posterior > 0.99, "{under:?}");
    }

    #[test]
    fn native_latex_finite_sum_and_product_unroll() {
        // `\sum_{i=1}^{3} i` = 1 + 2 + 3 = 6 (bare index body).
        let s = crate::compile_and_decide(
            "let answer = latex \"$\\sum_{i=1}^{3} i$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 6 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(s.ranked[0].posterior > 0.99, "{s:?}");
        // `\sum_{i=1}^{3} x_i` = x_1 + x_2 + x_3 (composes with subscripts): 2 + 3 + 4 = 9.
        let sx = crate::compile_and_decide(
            "observe x_1(2)\n\
             observe x_2(3)\n\
             observe x_3(4)\n\
             let answer = latex \"$\\sum_{i=1}^{3} x_i$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 9 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(sx.ranked[0].posterior > 0.99, "{sx:?}");
        // `\prod_{k=1}^{4} k` = 1 · 2 · 3 · 4 = 24.
        let p = crate::compile_and_decide(
            "let answer = latex \"$\\prod_{k=1}^{4} k$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 24 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(p.ranked[0].posterior > 0.99, "{p:?}");
    }

    #[test]
    fn native_latex_symbolic_and_integral_bigops_are_rejected() {
        // A symbolic upper bound (`n`) has no concrete count — cannot unroll, must reject.
        let symbolic = compile(
            "observe n(3)\n\
             let answer = latex \"$\\sum_{i=1}^{n} i$\"\n\
             ? answer\n",
        );
        assert!(
            symbolic.is_err(),
            "symbolic-bound sum must reject: {symbolic:?}"
        );
        // A definite integral is not a finite sum/product — must reject, never approximate.
        let integral = compile(
            "observe x(5)\n\
             let answer = latex \"$\\int_0^1 x$\"\n\
             ? answer\n",
        );
        assert!(integral.is_err(), "integral must reject: {integral:?}");
    }

    #[test]
    fn native_latex_deep_sum_body_does_not_overflow() {
        // A summation BODY that is a very deep juxtaposition forms a `Bin(Mul)` spine the latex
        // parser's MAX_DEPTH does not bound. Braces make the whole juxtaposition the sum's body
        // (`\sum_{i=1}^{2} {aaaa…}`), so it routes through the depth-budgeted `substitute_index`,
        // which must REJECT it (return an error) rather than overflow the thread stack. A
        // 20,000-letter braced body: this must return instead of aborting.
        let deep_body = "a".repeat(20_000);
        let src = format!(
            "observe a(1)\n\
             let answer = latex \"$\\sum_{{i=1}}^{{2}} {{{deep_body}}}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n"
        );
        // Either outcome is acceptable — the guarantee is that it returns instead of aborting.
        let _ = compile(&src);
    }

    #[test]
    fn native_latex_binomial_coefficient_computes() {
        // `\binom{5}{2}` = "5 choose 2" = 10 — the COUNT C(n,k), distinct from the ratio 5/2.
        let basic = crate::compile_and_decide(
            "let answer = latex \"$\\binom{5}{2}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 10 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(basic.ranked[0].posterior > 0.99, "{basic:?}");
        // `\dbinom{6}{3}` — the display-style spelling lowers to the same Binom = 20.
        let dbinom = crate::compile_and_decide(
            "let answer = latex \"$\\dbinom{6}{3}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 20 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(dbinom.ranked[0].posterior > 0.99, "{dbinom:?}");
        // Symmetry C(9,7) = C(9,2) = 36: the loop iterates over min(k, n-k)=2, not 7.
        let symm = crate::compile_and_decide(
            "let answer = latex \"$\\binom{9}{7}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 36 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(symm.ranked[0].posterior > 0.99, "{symm:?}");
        // Edge: C(4,0) = 1 (the empty-subset count) — the loop runs zero steps.
        let edge = crate::compile_and_decide(
            "let answer = latex \"$\\binom{4}{0}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(edge.ranked[0].posterior > 0.99, "{edge:?}");
        // Composes with surrounding arithmetic: \binom{4}{2} + \binom{3}{1} = 6 + 3 = 9.
        let composed = crate::compile_and_decide(
            "let answer = latex \"$\\binom{4}{2} + \\binom{3}{1}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 9 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(composed.ranked[0].posterior > 0.99, "{composed:?}");
    }

    #[test]
    fn native_latex_undecidable_binomials_are_rejected() {
        // A symbolic argument has no concrete count — cannot evaluate, must reject (never guess n/k).
        let symbolic = compile(
            "observe n(6)\n\
             observe k(2)\n\
             let answer = latex \"$\\binom{n}{k}$\"\n\
             ? answer\n",
        );
        assert!(
            symbolic.is_err(),
            "symbolic binomial must reject: {symbolic:?}"
        );
        // k > n is out of the supported domain (\binom{3}{5}) — reject rather than emit 0.
        let inverted = compile(
            "let answer = latex \"$\\binom{3}{5}$\"\n\
             ? answer\n",
        );
        assert!(inverted.is_err(), "k>n binomial must reject: {inverted:?}");
        // A result beyond the f64 exact-integer range (C(60,30) ≈ 1.18e17) is rejected rather than
        // emitting a silently-rounded literal.
        let too_large = compile(
            "let answer = latex \"$\\binom{60}{30}$\"\n\
             ? answer\n",
        );
        assert!(
            too_large.is_err(),
            "too-large binomial must reject: {too_large:?}"
        );
        // An upper argument beyond BINOM_N_CAP is rejected before looping.
        let oversized = compile(
            "let answer = latex \"$\\binom{2000}{2}$\"\n\
             ? answer\n",
        );
        assert!(
            oversized.is_err(),
            "oversized-n binomial must reject: {oversized:?}"
        );
    }

    #[test]
    fn native_latex_deep_binomial_argument_does_not_overflow() {
        // A binomial argument that is a very deep juxtaposition forms a `Bin(Mul)` spine the latex
        // parser's MAX_DEPTH does not bound. Braces make the whole juxtaposition the binomial's
        // `n` slot (`\binom{aaaa…}{2}`). The adapter reads that slot with the NON-recursive
        // `number_as_i64`, which returns `None` on the outermost `Bin` WITHOUT descending — so the
        // binomial is rejected without ever walking the spine, and compilation must RETURN (an
        // error) rather than overflow the thread stack. A 20,000-letter braced argument.
        let deep = "a".repeat(20_000);
        let src = format!(
            "let answer = latex \"$\\binom{{{deep}}}{{2}}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n"
        );
        // Either outcome is acceptable — the guarantee is that it returns instead of aborting.
        let _ = compile(&src);
    }

    #[test]
    fn native_latex_subscripts_bind_as_distinct_variables() {
        // `x_i` / `x_1` / `V_{max}` — a subscript names a DISTINCT variable, not a computation.
        // The adapter mangles the subscript into a flat `base_sub` identifier that binds to a
        // matching `observe`. Letter subscripts: x_i + x_j with x_i=5, x_j=8 → 13 (two distinct
        // observed quantities, NOT `x*(i+j)`).
        let letters = crate::compile_and_decide(
            "observe x_i(5)\n\
             observe x_j(8)\n\
             let answer = latex \"$x_i + x_j$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 13 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(letters.ranked[0].posterior > 0.99, "{letters:?}");
        // Braced multi-letter subscripts: c_{max} - c_{min} with c_max=100, c_min=30 → 70. The
        // `{max}` / `{min}` juxtaposition chains flatten back into the words `max`/`min`. (The base
        // is lowercase because the ADJ surface lexer — separately from this adapter — requires
        // `observe` identifiers to start lowercase; the mangled `c_max` binds to `observe c_max`.)
        let words = crate::compile_and_decide(
            "observe c_max(100)\n\
             observe c_min(30)\n\
             let answer = latex \"$c_{max} - c_{min}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 70 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(words.ranked[0].posterior > 0.99, "{words:?}");
        // Numeric subscripts name enumerated variables: x_1 * x_2 with x_1=6, x_2=7 → 42.
        let digits = crate::compile_and_decide(
            "observe x_1(6)\n\
             observe x_2(7)\n\
             let answer = latex \"$x_1 * x_2$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 42 to correct\n\
             ? correct\n",
        )
        .unwrap();
        assert!(digits.ranked[0].posterior > 0.99, "{digits:?}");
    }

    #[test]
    fn native_latex_deep_juxtaposed_subscript_does_not_overflow() {
        // A braced subscript of thousands of juxtaposed letters (`x_{aaaa…a}`) parses to a deep
        // left-associative `Bin(Mul)` spine that the latex parser's `MAX_DEPTH` does NOT bound
        // (juxtaposition is built in a loop). The subscript flattener MUST walk that spine
        // iteratively — a naive recursion would overflow the thread stack (an uncatchable abort /
        // DoS). This program must lower without panicking: the giant `x_aaaa…` identifier simply
        // never matches an `observe`, so `answer` binds nothing and the guarded contribution stays
        // dormant — compilation completes, which is the point (no stack overflow).
        let deep = "a".repeat(20_000);
        let src = format!(
            "observe x_a(1)\n\
             let answer = latex \"$x_{{{deep}}}$\"\n\
             prior 0.10 for correct\n\
             contributes 1000000 from answer == 1 to correct\n\
             ? correct\n"
        );
        // Either outcome is acceptable — the guarantee is that it returns instead of aborting.
        let _ = compile(&src);
    }

    #[test]
    fn native_latex_symbolic_root_degree_is_rejected() {
        // `\sqrt[k]{x}` — a symbolic degree has no numeric value, so the reciprocal
        // exponent `1/k` cannot be formed. It must be rejected, not silently
        // mislowered.
        let err = compile(
            "observe x(16)\n\
             let answer = latex \"$\\sqrt[k]{x}$\"\n\
             ? answer\n",
        );
        assert!(
            err.is_err(),
            "symbolic root degree must be rejected: {err:?}"
        );
    }

    #[test]
    fn native_latex_zero_root_degree_is_rejected() {
        // `\sqrt[0]{x}` — a zero degree would make the exponent `1/0` undefined, so
        // it is rejected at adapt time (positive integer degrees only).
        let err = compile(
            "observe x(16)\n\
             let answer = latex \"$\\sqrt[0]{x}$\"\n\
             ? answer\n",
        );
        assert!(err.is_err(), "zero root degree must be rejected: {err:?}");
    }

    #[test]
    fn all_relational_operators_parse() {
        for (src, want) in [
            ("constrain a >= 1", crate::ast::RelOp::Ge),
            ("constrain a <= 1", crate::ast::RelOp::Le),
            ("constrain a > 1", crate::ast::RelOp::Gt),
            ("constrain a < 1", crate::ast::RelOp::Lt),
            ("constrain a == 1", crate::ast::RelOp::Eq),
            ("constrain a = 1", crate::ast::RelOp::Eq),
            ("constrain a != 1", crate::ast::RelOp::Ne),
        ] {
            let lowered = compile(src).unwrap();
            assert_eq!(lowered.constraints.constraints[0].op, want, "for {src:?}");
        }
    }

    #[test]
    fn a_pure_rulebook_has_an_empty_constraint_system() {
        let lowered = compile("prior 0.10 for acs\n? acs").unwrap();
        assert!(lowered.constraints.is_empty());
    }

    // ---- ADJ73 PR-C: precedence surface syntax (functional + priority tiers) ----

    /// `functional` + `priority:` lower into the engine so a higher-tier rule GOVERNS a
    /// conflicting lower-tier one (the whole point — surface syntax over the merged engine).
    #[test]
    fn functional_and_priority_tiers_resolve_a_conflict() {
        use logic_engine::{enumerate_governing, GovernStatus};
        let src = "\
functional timing(decision)
relate stable_routine_pending(yes)
rule { head: timing(await_culture) when: stable_routine_pending(yes) priority: specific }
rule { head: timing(treat_now) when: stable_routine_pending(yes) priority: default }
? timing($D)";
        let lowered = compile(src).unwrap();
        let res = enumerate_governing(&lowered.queries[0], &lowered.kb);
        let governing: Vec<&CoreTerm> = res.governing().map(|a| &a.term).collect();
        assert_eq!(
            governing.len(),
            1,
            "exactly one answer should govern: {res:?}"
        );
        // the `specific` tier governs; the `default` is defeated but retained.
        assert!(matches!(
            governing[0],
            CoreTerm::Compound { functor, args }
                if functor == "timing" && args == &[CoreTerm::Atom("await_culture".into())]
        ));
        assert!(!res.has_conflict());
        let defeated = res
            .answers
            .iter()
            .find(|a| {
                matches!(&a.term, CoreTerm::Compound { args, .. }
                if args == &[CoreTerm::Atom("treat_now".into())])
            })
            .unwrap();
        assert!(matches!(defeated.status, GovernStatus::Defeated { .. }));
    }

    /// Two equal tiers on a functional predicate → an unresolved CONFLICT (no governor).
    #[test]
    fn equal_tiers_on_a_functional_predicate_conflict() {
        use logic_engine::enumerate_governing;
        let prog = "\
functional pick(x)
relate gate(t)
rule { head: pick(a) when: gate(t) priority: authoritative }
rule { head: pick(b) when: gate(t) priority: authoritative }
? pick($X)";
        let lowered = compile(prog).unwrap();
        let res = enumerate_governing(&lowered.queries[0], &lowered.kb);
        assert!(
            res.has_conflict(),
            "equal tiers must conflict, not silently pick: {res:?}"
        );
        assert_eq!(res.governing().count(), 0);
    }

    /// A non-functional predicate is unaffected — every derivation governs (back-compat).
    #[test]
    fn priority_without_functional_leaves_every_answer_governing() {
        use logic_engine::enumerate_governing;
        let prog = "\
relate gate(t)
rule { head: note(a) when: gate(t) priority: specific }
rule { head: note(b) when: gate(t) priority: default }
? note($X)";
        let lowered = compile(prog).unwrap();
        let res = enumerate_governing(&lowered.queries[0], &lowered.kb);
        assert_eq!(res.governing().count(), 2, "non-functional → both govern");
        assert!(!res.has_conflict());
    }

    /// An unknown priority tier is a clean lowering error, not a silent default.
    #[test]
    fn unknown_priority_tier_is_rejected() {
        let err =
            compile("relate g(t)\nrule { head: h(a) when: g(t) priority: urgent }").unwrap_err();
        assert!(
            format!("{err:?}").contains("UnknownPriorityTier"),
            "expected UnknownPriorityTier, got {err:?}"
        );
    }

    // ---- ADJ73 PR-B: context precedence surface (`context:` + `context_order`) ----

    /// `context_order { higher > lower }` + `context:` on rules → the higher-context rule
    /// governs the lower-context one, and context precedence BEATS the priority tier (lex
    /// superior): the broad reading governs despite carrying the lower `default` tier.
    #[test]
    fn context_order_and_context_resolve_lex_superior() {
        use logic_engine::enumerate_governing;
        let prog = "\
functional means(term, reading)
context_order { ninth_circuit > district_court }
relate gate(t)
rule { head: means(waters, broad) when: gate(t) priority: default context: ninth_circuit }
rule { head: means(waters, narrow) when: gate(t) priority: authoritative context: district_court }
? means(waters, $R)";
        let lowered = compile(prog).unwrap();
        let res = enumerate_governing(&lowered.queries[0], &lowered.kb);
        let gov: Vec<&CoreTerm> = res.governing().map(|a| &a.term).collect();
        assert_eq!(gov.len(), 1, "exactly one governs: {res:?}");
        assert!(matches!(gov[0], CoreTerm::Compound { args, .. }
            if args == &[CoreTerm::Atom("waters".into()), CoreTerm::Atom("broad".into())]));
        assert!(!res.has_conflict());
    }

    /// A multi-edge `context_order` lowers every edge (transitive: federal > circuit > state).
    #[test]
    fn context_order_lowers_multiple_edges_transitively() {
        let prog = "\
context_order { federal > circuit, circuit > state }
relate x(t)
rule { head: r(a) when: x(t) }";
        let lowered = compile(prog).unwrap();
        // federal transitively outranks state via circuit.
        assert!(lowered.kb.context_outranks("federal", "state"));
        assert!(lowered.kb.context_outranks("federal", "circuit"));
        assert!(!lowered.kb.context_outranks("state", "federal"));
    }

    // ---- ADJ-RULE-SUBSTRATE RS-1: formula application as a sub-expression ----

    #[test]
    fn formula_calls_formula_composes_and_carries_both_cites() {
        // `ratio` applies `quotient` in its BODY (formula-calls-formula). The
        // engine expands the application on the CPU and composes the provenance
        // chain: ratio's own cite is primary; quotient's rides as a corroboration.
        let src = r#"
            formulabook f {
                formula quotient(dividend, divisor) = dividend / divisor
                    source "quotient def" locator "q-loc" trust authoritative
                formula ratio(numerator, denominator) = quotient(numerator, denominator)
                    source "ratio def" locator "r-loc" trust authoritative
            }
            observe numerator(3)
            observe denominator(4)
            ? ratio(numerator, denominator)
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered
            .kb
            .derived_for("ratio")
            .expect("ratio bound a derived value");
        assert!((d.value - 0.75).abs() < 1e-9, "3/4 = 0.75, got {}", d.value);
        let prov = d.provenance.as_ref().expect("carries composed provenance");
        assert_eq!(prov.source, "ratio def", "ratio's cite is primary");
        assert_eq!(
            d.formula_sources
                .iter()
                .map(|source| source.source.as_str())
                .collect::<Vec<_>>(),
            vec!["ratio def", "quotient def"],
            "lossless formula sources stay independently verifiable"
        );
        // quotient's cite composes in as a corroboration — both are auditable.
        assert!(
            prov.corroborations
                .iter()
                .any(|c| c.source == "quotient def"),
            "quotient's cite composed as a corroboration: {:?}",
            prov.corroborations
        );
    }

    #[test]
    fn nested_application_in_arguments_expands() {
        // An application may appear in ANOTHER application's arguments:
        // `ratio(product(a, b), c)` — the engine expands inside-out. 6*? no:
        // product(2,3)=6, then ratio(6, 4) = 6/4 = 1.5.
        let src = r#"
            formulabook f {
                formula quotient(dividend, divisor) = dividend / divisor
                    source "q" trust authoritative
                formula product(factor_one, factor_two) = factor_one * factor_two
                    source "p" trust authoritative
                formula ratio(numerator, denominator) = quotient(numerator, denominator)
                    source "r" trust authoritative
            }
            observe a(2)
            observe b(3)
            observe c(4)
            let composed = ratio(product(a, b), c)
            ? composed
        "#;
        let lowered = compile(src).unwrap();
        let d = lowered.kb.derived_for("composed").unwrap();
        assert!(
            (d.value - 1.5).abs() < 1e-9,
            "(2*3)/4 = 1.5, got {}",
            d.value
        );
    }

    #[test]
    fn self_referential_formula_is_a_clean_recursion_error() {
        // `loop(x) = loop(x)` would expand forever; the depth guard turns it into a
        // clean typed error rather than a stack overflow or a hang.
        let src = r#"
            formulabook f {
                formula loop(x) = loop(x)
                    source "s" trust inferred
            }
            observe x(1)
            ? loop(x)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::FormulaRecursionTooDeep { ref formula, .. })
                    if formula == "loop"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn exponentially_branching_composition_trips_the_size_guard_not_the_stack() {
        // ADVERSARIAL DoS REPRO. A formula whose body reuses its parameter twice
        // (`pᵢ(x) = pᵢ₋₁(x) * pᵢ₋₁(x)`) doubles the expanded node count at every rung
        // while depth grows only LINEARLY — so the depth guard alone would let ~14
        // rungs balloon past 2¹⁴ nodes and, at higher rungs, exhaust memory. The
        // shared node budget (`FORMULA_MAX_EXPANSION_NODES`) is the real defense: it
        // bails the instant the cap is crossed, in O(cap) time, with a specific typed
        // error — NOT a hang, an OOM, or a stack overflow. (Verified out-of-band:
        // with the cap lifted, the 20-rung bomb takes ~4.6s and quadruples per added
        // rung; with the cap in place it errors in well under a millisecond.)
        //
        // 22 rungs => the fully-expanded tree would hold ~2²² leaves; the guard must
        // trip long before that. We only assert the *kind* of error, so the exact cap
        // value can move without churning this test.
        let mut src = String::from("formulabook bomb {\n");
        src.push_str("    formula p0(x) = x * x\n        source \"s\" trust inferred\n");
        for i in 1..=22 {
            src.push_str(&format!(
                "    formula p{i}(x) = p{prev}(x) * p{prev}(x)\n        source \"s\" trust inferred\n",
                prev = i - 1
            ));
        }
        src.push_str("}\nobserve x(1)\n? p22(x)\n");

        let err = compile(&src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::FormulaExpansionTooLarge { .. })
            ),
            "exponential composition must trip the size guard, got {err:?}"
        );
    }

    #[test]
    fn deep_operator_spine_trips_the_nesting_guard_not_the_stack() {
        // ADVERSARIAL DoS REPRO #2 — the DEPTH vector the size budget cannot cover.
        // A left-leaning operator spine (`x + 0 + 0 + … + 0`) is one node wide per
        // level but arbitrarily DEEP; the expansion/substitution/clone walkers descend
        // it one native stack frame per level. With ONLY the 10 000-node size budget,
        // a deep spine builds thousands of stack frames before the budget (which trips
        // at the BOTTOM of the descent) fires — a stack overflow / SIGABRT, not a
        // catchable error. The nesting guard (`FORMULA_MAX_NODE_DEPTH`) caps the
        // lowering walkers' recursion, so the spine becomes a clean typed error.
        //
        // We build the spine AS AN AST directly (not from source) to isolate the
        // lowering guard: the upstream recursive-descent parser has its own, separate
        // deep-expression limit — a pre-existing walker this rung does not touch —
        // that would overflow the ~2 MiB test-thread stack on a spine this deep before
        // lowering ever ran. Constructing the tree with an iterative loop and calling
        // `expand_applies` directly exercises exactly the code RS-1 added, and proves
        // it returns `FormulaNestingTooDeep` on a 2 MiB stack instead of aborting.
        let mut spine = ExprAst::Ref("x".to_string());
        for _ in 0..400 {
            spine = ExprAst::Bin(ArithOp::Add, Box::new(spine), Box::new(ExprAst::Lit(0.0)));
        }
        let formulas: HashMap<&str, &FormulaDef> = HashMap::new();
        let result = expand_applies(
            &spine,
            &formulas,
            &KnowledgeBase::new(),
            0,
            &AnnotationBudget::default(),
        );
        assert!(
            matches!(result, Err(LowerError::FormulaNestingTooDeep { limit }) if limit == FORMULA_MAX_NODE_DEPTH),
            "a deep operator spine must trip the nesting guard, got {result:?}"
        );
    }

    #[test]
    fn source_operator_spine_is_rejected_during_adapter_construction() {
        let expression = std::iter::repeat_n("0", 400)
            .collect::<Vec<_>>()
            .join(" + ");
        let result = compile(&format!("let result = {expression}"));
        assert!(
            matches!(
                result,
                Err(crate::CompileError::Adapt(
                    crate::adapter::AdapterError::ExpressionTooDeep { limit: 96 }
                ))
            ),
            "a source spine must be bounded before a deep AST is constructed, got {result:?}"
        );
    }

    #[test]
    fn precondition_dependencies_reject_out_of_scope_and_absent_leaves() {
        use logic_engine::compute::DerivationNode;

        let leaf = DerivationNode::Leaf {
            slot: "value".to_string(),
            value: 1.0,
            fact_id: FactId(0),
        };
        let kb = KnowledgeBase::new();
        let out_of_scope = precondition_dependencies(&leaf, 0, 0, &kb)
            .expect_err("the snapshot excludes fact zero");
        assert!(out_of_scope.contains("outside computation scope"));

        let absent = precondition_dependencies(&leaf, 1, 0, &kb)
            .expect_err("a visible ID still has to resolve to a stored fact");
        assert!(absent.contains("absent from the KB"));
    }

    #[test]
    fn unknown_formula_application_is_a_clean_error() {
        // An `IDENT(args)` whose callee is no registered formula is a specific,
        // typed error — distinct from an aggregation or a built-in call.
        let src = r#"
            formulabook f {
                formula a(x) = nope(x)
                    source "s" trust inferred
            }
            observe x(1)
            ? a(x)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::FormulaUnknown { ref name })
                    if name == "nope"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn arity_mismatch_in_application_is_a_clean_error() {
        // Applying a 2-parameter formula to 1 argument is a clean arity error.
        let src = r#"
            formulabook f {
                formula quotient(dividend, divisor) = dividend / divisor
                    source "s" trust authoritative
                formula bad(x) = quotient(x)
                    source "s" trust inferred
            }
            observe x(1)
            ? bad(x)
        "#;
        let err = compile(src).unwrap_err();
        assert!(
            matches!(
                err,
                crate::CompileError::Lower(LowerError::FormulaArity {
                    ref formula, expected: 2, got: 1
                }) if formula == "quotient"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn rulebook_branches_on_a_formula_and_fires() {
        // `contributes … from bmi(body_mass, height) >= 30 to obese` — a rulebook
        // BRANCHING ON A FORMULA. The engine computes BMI on the CPU, gates the
        // saturating LR on it, and the verdict fires for a high-BMI case.
        let src = r#"
            dictionary v { define obese : hypothesis }
            formulabook m {
                formula bmi(body_mass, height) = body_mass / (height * height)
                    source "WHO BMI definition." trust authoritative
            }
            rulebook classify {
                use v
                prior 0.1 for obese trust inferred
                contributes 1000000 from bmi(body_mass, height) >= 30 to obese
                    source "WHO obesity threshold." trust authoritative
            }
            observe body_mass(100)
            observe height(1.7)
            ? obese
        "#;
        let lowered = compile(src).unwrap();
        // The BMI was computed into a derived slot the predicate gates on.
        let bmi = lowered
            .kb
            .derived_for("bmi")
            .expect("bmi computed for the branch");
        assert!(
            (bmi.value - 34.602).abs() < 0.01,
            "bmi ≈ 34.6, got {}",
            bmi.value
        );
        // The query saturates: the branch fired.
        let query = &lowered.queries[0];
        match search(query, &lowered.kb, SearchMode::LRAggregate) {
            SearchResult::LRAggregateResult { posterior, .. } => {
                assert!(
                    posterior > 0.9999,
                    "obese fires (saturates), got {posterior}"
                );
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn rulebook_branch_on_formula_stays_at_prior_below_threshold() {
        // The mirror: a sub-threshold BMI does NOT fire the branch; the posterior
        // stays at the prior. Proves the branch is a real CPU comparison, not an
        // always-on contribution.
        let src = r#"
            dictionary v { define obese : hypothesis }
            formulabook m {
                formula bmi(body_mass, height) = body_mass / (height * height)
                    source "WHO BMI definition." trust authoritative
            }
            rulebook classify {
                use v
                prior 0.1 for obese trust inferred
                contributes 1000000 from bmi(body_mass, height) >= 30 to obese
                    source "WHO obesity threshold." trust authoritative
            }
            observe body_mass(65)
            observe height(1.75)
            ? obese
        "#;
        let lowered = compile(src).unwrap();
        let query = &lowered.queries[0];
        match search(query, &lowered.kb, SearchMode::LRAggregate) {
            SearchResult::LRAggregateResult { posterior, .. } => {
                assert!(
                    (posterior - 0.1).abs() < 1e-6,
                    "obese stays at the 0.1 prior (branch did not fire), got {posterior}"
                );
            }
            other => panic!("expected LRAggregateResult, got {other:?}"),
        }
    }

    #[test]
    fn deferred_rhs_abstention_does_not_publish_the_lhs() {
        let src = r#"
            formulabook guarded {
                formula identity(x) = x
                    source "identity definition" trust authoritative
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            prior 0.1 for high
            contributes 100 from identity(numerator) >= quotient(identity, denominator) to high
                source "comparison rule" trust authoritative
            observe numerator(8)
            observe denominator(0)
            ? high
        "#;

        let lowered = compile(src).expect("a failed RHS guard is a typed abstention");
        assert!(
            lowered.kb.derived_for("identity").is_none(),
            "the staged LHS must not escape an incomplete branch"
        );
        assert_eq!(lowered.formula_abstentions.len(), 1);
        assert_eq!(lowered.formula_abstentions[0].formula, "quotient");
    }

    #[test]
    fn successful_deferred_rhs_formula_provenance_reaches_the_clause() {
        let src = r#"
            formulabook formulas {
                formula identity(x) = x
                    source "identity definition" trust authoritative
                formula threshold_value(x) = x + 0
                    source "threshold definition" trust authoritative
            }
            prior 0.1 for high
            contributes 100 from identity(value) >= threshold_value(identity) to high
                source "comparison rule" trust authoritative
            observe value(8)
            observe threshold(7.5)
            ? high
        "#;

        let lowered = compile(src).expect("both deferred formula sides should expand");
        let clauses = lowered.kb.predicate_contributions_for(&core_atom("high"));
        assert_eq!(clauses.len(), 1);
        assert_eq!(clauses[0].provenance.source, "comparison rule");
        assert!(clauses[0]
            .provenance
            .corroborations
            .iter()
            .any(|citation| citation.source == "threshold definition"));
    }

    #[test]
    fn formula_precondition_abstains_without_publishing_a_value() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            ? quotient(numerator, denominator)
        "#;

        let lowered = compile(src).expect("a false domain guard is not a compile error");
        assert!(lowered.kb.derived_for("quotient").is_none());
        assert_eq!(lowered.formula_abstentions.len(), 1);
        let abstention = &lowered.formula_abstentions[0];
        assert_eq!(abstention.formula, "quotient");
        assert_eq!(abstention.predicate, "nonzero");
        assert_eq!(abstention.actual, Some(0.0));
    }

    #[test]
    fn unresolved_formula_precondition_abstains_distinctly() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe numerator(8)
            ? quotient(numerator, denominator)
        "#;

        let lowered = compile(src).expect("an unresolved guard is a typed abstention");
        let abstention = &lowered.formula_abstentions[0];
        assert_eq!(abstention.actual, None);
        assert!(abstention
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("UnknownSlot")));
    }

    #[test]
    fn guard_trace_retains_exact_underflowing_direct_observation() {
        let src = r#"
            formulabook guarded {
                formula identity(x) = x
                    requires nonzero(x)
                    source "identity domain" trust authoritative
            }
            observe tiny(1e-400)
            ? identity(tiny)
        "#;

        let lowered = compile(src).expect("exact nonzero observation must pass");
        let execution = &lowered.formula_executions[0];
        assert_eq!(execution.body, FormulaBodyTrace::Evaluated);
        assert_eq!(execution.guards.len(), 1);
        let guard = &execution.guards[0];
        assert_eq!(guard.outcome, FormulaGuardOutcome::Passed);
        assert_eq!(guard.value, Some(0.0));
        assert!(guard
            .exact
            .as_ref()
            .is_some_and(|value| !value.numerator().is_zero()));
        assert!(matches!(guard.plan.as_ref(), Some(ComputeExpr::Ref(slot)) if slot == "tiny"));
        assert!(matches!(
            guard.tree.as_ref(),
            Some(DerivationNode::Leaf {
                fact_id: FactId(0),
                ..
            })
        ));
    }

    #[test]
    fn guard_trace_keeps_earlier_pass_when_later_guard_fails() {
        let src = r#"
            formulabook guarded {
                formula first(a, b) = a
                    requires nonzero(a), nonzero(b)
                    source "two-input domain" trust authoritative
            }
            observe left(2)
            observe right(0)
            ? first(left, right)
        "#;

        let lowered = compile(src).expect("false guard is a typed abstention");
        let execution = &lowered.formula_executions[0];
        assert_eq!(execution.body, FormulaBodyTrace::WithheldPreconditionFailed);
        assert_eq!(
            execution
                .guards
                .iter()
                .map(|guard| guard.outcome)
                .collect::<Vec<_>>(),
            [FormulaGuardOutcome::Passed, FormulaGuardOutcome::Failed]
        );
        assert!(lowered.kb.derived_for("first").is_none());
        assert_eq!(lowered.formula_abstentions[0].guards, execution.guards);
    }

    #[test]
    fn nested_guard_trace_preserves_outer_pass_before_inner_failure() {
        let src = r#"
            formulabook guarded {
                formula inner(a, b) = a / b
                    requires nonzero(b)
                    source "inner domain" trust authoritative
                formula outer(a, b) = inner(a, b)
                    requires nonzero(a)
                    source "outer domain" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            ? outer(numerator, denominator)
        "#;

        let lowered = compile(src).expect("nested false guard is a typed abstention");
        let execution = &lowered.formula_executions[0];
        assert_eq!(
            execution
                .formula_sequence
                .iter()
                .map(|application| application.formula.as_str())
                .collect::<Vec<_>>(),
            ["outer", "inner"]
        );
        assert_eq!(
            execution
                .guards
                .iter()
                .map(|guard| (guard.formula.as_str(), guard.outcome))
                .collect::<Vec<_>>(),
            [
                ("outer", FormulaGuardOutcome::Passed),
                ("inner", FormulaGuardOutcome::Failed),
            ]
        );
        assert!(lowered.kb.derived_for("outer").is_none());
    }

    #[test]
    fn exact_nonzero_query_literal_uses_its_retained_rational_identity() {
        let src = r#"
            formulabook guarded {
                formula identity(x) = x
                    requires nonzero(x)
                    source "identity domain" trust authoritative
            }
            ? identity(1e-400)
        "#;

        let lowered = compile(src).expect("an exact nonzero rational must not become zero");
        let result = lowered.kb.derived_for("identity").unwrap();
        assert_eq!(result.value, 0.0);
        assert!(result
            .exact
            .as_ref()
            .is_some_and(|value| !value.numerator().is_zero()));
    }

    #[test]
    fn unguarded_formula_keeps_existing_literal_narrowing_behavior() {
        let src = r#"
            formulabook formulas {
                formula identity(x) = x
                    source "identity definition" trust authoritative
            }
            let result = identity(0.1)
        "#;

        let lowered = compile(src).expect("unguarded formulas do not run guard precision checks");
        assert!((lowered.kb.derived_for("result").unwrap().value - 0.1).abs() < f64::EPSILON);
    }

    #[test]
    fn guard_precision_check_ignores_an_unconsumed_parameter() {
        let src = r#"
            formulabook formulas {
                formula first(a, b) = a
                    requires nonzero(a)
                    source "first definition" trust authoritative
            }
            let result = first(1, 0.1)
        "#;

        let lowered = compile(src).expect("only literals consumed by a guard are checked");
        assert_eq!(lowered.kb.derived_for("result").unwrap().value, 1.0);
    }

    #[test]
    fn guard_accepts_exact_identity_carried_through_an_earlier_binding() {
        let src = r#"
            formulabook formulas {
                formula identity(x) = x
                    source "identity definition" trust authoritative
                formula guarded(x) = x
                    requires nonzero(x)
                    source "guarded definition" trust authoritative
            }
            let narrowed = identity(1e-400)
            let result = guarded(narrowed)
        "#;

        let lowered = compile(src).expect("identity preserves the exact rational sidecar");
        assert!(lowered.formula_abstentions.is_empty());
        assert!(lowered.kb.derived_for("result").is_some());
    }

    #[test]
    fn guard_rejects_an_exact_observation_after_an_operation_discards_exactness() {
        let src = r#"
            formulabook formulas {
                formula sine(x) = latex "$\sin(x)$"
                    source "sine definition" trust authoritative
                formula guarded(x) = x
                    requires nonzero(x)
                    source "guarded definition" trust authoritative
            }
            observe tiny(1e-400)
            let transformed = sine(tiny)
            let result = guarded(transformed)
        "#;

        assert!(matches!(
            compile(src),
            Err(crate::CompileError::Lower(
                LowerError::FormulaArgumentPrecisionLoss { ref parameter, .. }
            )) if parameter == "x"
        ));
    }

    #[test]
    fn observed_binding_shadows_an_unrelated_lossy_derived_marker() {
        let src = r#"
            formulabook formulas {
                formula identity(x) = x
                    source "identity definition" trust authoritative
                formula guarded(x) = x
                    requires nonzero(x)
                    source "guarded definition" trust authoritative
            }
            let x = identity(1e-400)
            observe x(1)
            let result = guarded(x)
        "#;

        let lowered = compile(src).expect("guard resolution must match observed-first evaluation");
        assert_eq!(lowered.kb.derived_for("result").unwrap().value, 1.0);
    }

    #[test]
    fn exact_nonzero_expression_literal_uses_its_retained_rational_identity() {
        let src = r#"
            formulabook guarded {
                formula identity(x) = x
                    requires nonzero(x)
                    source "identity domain" trust authoritative
            }
            let result = identity(1e-400)
        "#;

        let lowered = compile(src).expect("an exact nonzero rational must satisfy nonzero");
        assert!(lowered.formula_abstentions.is_empty());
        assert!(lowered.kb.derived_for("result").is_some());
    }

    #[test]
    fn composed_guard_computes_from_exact_literals_before_narrowing() {
        let src = r#"
            formulabook guarded {
                formula separation(x, y) = x
                    requires nonzero(x - y)
                    source "distinct values" trust authoritative
            }
            let result = separation(9007199254740993, 9007199254740992)
        "#;

        let lowered = compile(src).expect("exact subtraction is one, not rounded zero");
        assert!(lowered.formula_abstentions.is_empty());
        let result = lowered.kb.derived_for("result").unwrap();
        assert_eq!(
            result.exact.as_ref().unwrap().numerator().to_string(),
            "9007199254740993"
        );
    }

    #[test]
    fn composed_guard_uses_exact_observed_values() {
        let src = r#"
            formulabook guarded {
                formula separation(x, y) = x
                    requires nonzero(x - y)
                    source "distinct values" trust authoritative
            }
            observe x_value(9007199254740993)
            observe y_value(9007199254740992)
            let result = separation(x_value, y_value)
        "#;

        let lowered = compile(src).expect("observed exact values retain rational sidecars");
        assert!(lowered.formula_abstentions.is_empty());
        assert!(lowered.kb.derived_for("result").is_some());
    }

    #[test]
    fn deeply_nested_precondition_hits_the_formula_depth_guard() {
        let mut guard = ExprAst::Ref("x".to_string());
        for _ in 0..150 {
            guard = ExprAst::Bin(ArithOp::Add, Box::new(guard), Box::new(ExprAst::Lit(0.0)));
        }
        let formula = FormulaDef {
            name: "identity".to_string(),
            params: vec!["x".to_string()],
            steps: Vec::new(),
            body: ExprAst::Ref("x".to_string()),
            preconditions: vec![FormulaPrecondition {
                predicate: "nonzero".to_string(),
                arguments: vec![guard],
            }],
            annotations: vec![
                Annotation::Source("identity domain".to_string()),
                Annotation::Meta {
                    key: "trust".into(),
                    value: "authoritative".into(),
                },
            ],
        };

        assert!(matches!(
            validate_formula(&formula),
            Err(LowerError::FormulaNestingTooDeep { limit })
                if limit == FORMULA_MAX_NODE_DEPTH
        ));
    }

    #[test]
    fn invalid_guard_arithmetic_is_an_execution_error_not_unresolved_input() {
        let src = r#"
            formulabook guarded {
                formula identity(a, b) = a
                    requires nonzero(a / b)
                    source "guarded identity" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            ? identity(numerator, denominator)
        "#;

        assert!(matches!(
            compile(src),
            Err(crate::CompileError::Lower(LowerError::ComputationFailed {
                ref detail, ..
            })) if detail.contains("DivisionByZero")
        ));
    }

    #[test]
    fn dependent_lets_propagate_the_original_formula_abstention() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            let first = quotient(numerator, denominator)
            let second = first + 1
        "#;

        let lowered = compile(src).expect("dependent unavailable values remain abstentions");
        assert!(lowered.kb.derived_for("first").is_none());
        assert!(lowered.kb.derived_for("second").is_none());
        assert_eq!(
            lowered
                .formula_abstentions
                .iter()
                .map(|value| value.name.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert!(lowered
            .formula_abstentions
            .iter()
            .all(|value| value.formula == "quotient"));
    }

    #[test]
    fn successful_let_rebinding_clears_a_cached_abstention() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            let result = quotient(numerator, denominator)
            let result = numerator + 1
            let downstream = result + 1
        "#;

        let lowered = compile(src).expect("a successful rebind restores availability");
        assert_eq!(lowered.kb.derived_for("result").unwrap().value, 9.0);
        assert_eq!(lowered.kb.derived_for("downstream").unwrap().value, 10.0);
        assert_eq!(lowered.formula_abstentions.len(), 1);
    }

    #[test]
    fn later_observation_clears_a_cached_abstention() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            let result = quotient(numerator, denominator)
            observe result(7)
            let downstream = result + 1
        "#;

        let lowered = compile(src).expect("an observation supersedes stale unavailability");
        assert_eq!(lowered.kb.derived_for("downstream").unwrap().value, 8.0);
        assert_eq!(lowered.formula_abstentions.len(), 1);
    }

    #[test]
    fn successful_direct_rebinding_clears_a_cached_abstention() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            ? quotient(numerator, denominator)
            observe denominator(2)
            ? quotient(numerator, denominator)
            let downstream = quotient + 1
        "#;

        let lowered = compile(src).expect("a successful query rebind restores availability");
        assert_eq!(lowered.kb.derived_for("quotient").unwrap().value, 4.0);
        assert_eq!(lowered.kb.derived_for("downstream").unwrap().value, 5.0);
        assert_eq!(lowered.formula_abstentions.len(), 1);
    }

    #[test]
    fn guard_fact_ids_respect_each_derived_predecessor_scope() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
            }
            observe a(1)
            observe b(0)
            let x = a + b
            let y = x + 1
            let denominator = y - 2
            let x = b + 2
            ? quotient(a, denominator)
        "#;

        let lowered = compile(src).expect("a false guard remains a typed abstention");
        assert_eq!(lowered.formula_abstentions.len(), 1);
        assert_eq!(
            lowered.formula_abstentions[0].fact_ids,
            vec![FactId(0), FactId(1)],
            "the old x binding consumed both a and b; the later x must not shadow it"
        );
        assert_eq!(
            lowered.formula_abstentions[0]
                .computation_ids
                .iter()
                .map(|id| id.0)
                .collect::<Vec<_>>(),
            vec![2, 1, 0],
            "the root-first closure must retain the old x computation, not rebinding 3"
        );
    }

    #[test]
    fn nested_formula_precondition_propagates_to_the_outer_binding() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    requires nonzero(b)
                    source "division domain" trust authoritative
                formula ratio(a, b) = quotient(a, b)
                    source "ratio definition" trust authoritative
            }
            observe numerator(8)
            observe denominator(0)
            let result = ratio(numerator, denominator)
        "#;

        let lowered = compile(src).expect("nested guard failure is an abstention");
        assert!(lowered.kb.derived_for("result").is_none());
        assert_eq!(lowered.formula_abstentions.len(), 1);
        assert_eq!(lowered.formula_abstentions[0].name, "result");
        assert_eq!(lowered.formula_abstentions[0].formula, "quotient");
    }

    #[test]
    fn nonzero_accepts_negative_values() {
        let src = r#"
            formulabook guarded {
                formula identity(x) = x
                    requires nonzero(x)
                    source "identity domain" trust authoritative
            }
            observe input(-2)
            ? identity(input)
        "#;

        let lowered = compile(src).expect("negative values are nonzero");
        assert_eq!(lowered.kb.derived_for("identity").unwrap().value, -2.0);
        assert!(lowered.formula_abstentions.is_empty());
    }

    #[test]
    fn malformed_formula_preconditions_are_typed_errors() {
        let unknown = r#"
            formulabook guarded {
                formula identity(x) = x requires positive(x)
                    source "identity domain" trust authoritative
            }
        "#;
        assert!(matches!(
            compile(unknown),
            Err(crate::CompileError::Lower(LowerError::FormulaUnknownPrecondition {
                ref predicate, ..
            })) if predicate == "positive"
        ));

        let arity = r#"
            formulabook guarded {
                formula identity(x) = x requires nonzero()
                    source "identity domain" trust authoritative
            }
        "#;
        assert!(matches!(
            compile(arity),
            Err(crate::CompileError::Lower(
                LowerError::FormulaPreconditionArity {
                    expected: 1,
                    got: 0,
                    ..
                }
            ))
        ));

        let nested_application = r#"
            formulabook guarded {
                formula identity(x) = x requires nonzero(identity(x))
                    source "identity domain" trust authoritative
            }
        "#;
        assert!(matches!(
            compile(nested_application),
            Err(crate::CompileError::Lower(
                LowerError::FormulaPreconditionApplicationUnsupported { .. }
            ))
        ));
    }

    /// The reserved-name gate, one name at a time. `expand_rec` answers each of
    /// these itself before it ever looks in the user formula map, so a formula
    /// that reuses the name is unreachable — and, before this gate existed, was
    /// accepted in silence.
    #[test]
    fn builtin_named_formula_exports_are_rejected() {
        for name in RUNTIME_BUILTIN_FORMULAS {
            let src = format!(
                r#"
                formulabook collide {{
                    formula {name}(x) = x + 1
                        requires nonzero(x)
                        source "collision" trust authoritative
                }}
            "#
            );
            assert!(
                matches!(
                    compile(&src),
                    Err(crate::CompileError::Lower(LowerError::ReservedFormulaName {
                        ref formula
                    })) if formula == name
                ),
                "`{name}` is dispatched as a built-in, so declaring it must not compile"
            );
        }
    }

    /// The behaviour the gate exists to prevent, stated as the scenario rather
    /// than the rule. Before the gate, this program compiled clean and answered
    /// `to_scientific = 0`: the built-in rendered the observed `a(0)`, the
    /// declared body never ran, and `requires nonzero(x)` never fired on a zero
    /// input. No abstention, no execution trace — so no downstream audit had
    /// anything to disagree with.
    #[test]
    fn a_builtin_name_cannot_silently_swallow_a_declared_guard() {
        let src = r#"
            formulabook collide {
                formula to_scientific(x) = x + 1
                    requires nonzero(x)
                    source "collision" trust authoritative
            }
            prior 0.1 for high
            contributes 100 from to_scientific(a) >= 1 to high
                source "comparison rule" trust authoritative
            observe a(0)
            ? high
        "#;

        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::ReservedFormulaName { .. }))
            ),
            "a guard that can never run must be a compile error, not a silent zero"
        );
    }

    /// Anti-drift, in the direction the constant can actually be wrong. Adding a
    /// name here that the runtime does NOT dispatch would reject a perfectly
    /// legal user formula, so every listed name must really be answered by
    /// `expand_rec` with no definition in scope. (The other direction — a
    /// built-in missing from the list — is what `builtin_named_formula_exports_
    /// are_rejected` above would stop covering, visibly, the moment it happens.)
    #[test]
    fn every_reserved_name_is_really_dispatched_by_the_runtime() {
        // Applications that are well-formed for each built-in's own signature.
        let applications = [
            ("floor", "floor(a)"),
            ("max", "max(a, 3)"),
            ("min", "min(a, 3)"),
            ("mod", "mod(a, 3)"),
            ("round_sig", "round_sig(a, 2)"),
            ("round_to", "round_to(a, 2)"),
            // The currency code is a bare identifier read verbatim, and the ADJ
            // surface lexer accepts only lowercase identifiers — hence `usd`.
            ("to_currency", "to_currency(a, usd)"),
            ("to_percent", "to_percent(a)"),
            ("to_scientific", "to_scientific(a)"),
        ];
        assert_eq!(
            applications.len(),
            RUNTIME_BUILTIN_FORMULAS.len(),
            "a built-in was added without extending this dispatch check"
        );
        for (name, application) in applications {
            assert!(
                RUNTIME_BUILTIN_FORMULAS.contains(&name),
                "{name} is not in the reserved list"
            );
            // No `formulabook` at all: if the runtime did not answer this name
            // itself, the lookup would fail as an unknown formula.
            let src = format!(
                r#"
                prior 0.1 for high
                contributes 100 from {application} >= 1 to high
                    source "comparison rule" trust authoritative
                observe a(4)
                ? high
            "#
            );
            assert!(
                compile(&src).is_ok(),
                "{name} is listed as a built-in but the runtime did not dispatch it"
            );
        }
    }

    /// The grammar-level twin of the built-in gate. `agg` is listed before
    /// `apply` in `factor`, so `sum(a)` becomes an aggregation over the slot `a`
    /// at parse time — the formula map is never consulted. A one-parameter
    /// `formula sum(x) … requires nonzero(x)` was therefore as unreachable as a
    /// `to_scientific` one, and compiled just as silently.
    #[test]
    fn one_parameter_aggregation_named_formulas_are_rejected() {
        for name in ["sum", "count", "min", "max", "avg"] {
            let src = format!(
                r#"
                formulabook collide {{
                    formula {name}(x) = x + 1
                        requires nonzero(x)
                        source "collision" trust authoritative
                }}
            "#
            );
            assert!(
                matches!(
                    compile(&src),
                    Err(crate::CompileError::Lower(LowerError::ReservedFormulaName {
                        ref formula
                    })) if formula == name
                ),
                "one-parameter `{name}` is swallowed by the `agg` production"
            );
        }
    }

    /// The gate is arity-aware on purpose. `agg` matches exactly ONE identifier
    /// argument, so a two-parameter `sum` is reached normally — and one is
    /// shipped (`arithmetic.adj`'s `formula sum(addend_one, addend_two)`).
    /// Reserving the bare name would have broken a byte-pinned library for a
    /// collision that cannot occur.
    #[test]
    fn multi_parameter_aggregation_named_formulas_stay_legal() {
        let src = r#"
            formulabook arith {
                formula sum(addend_one, addend_two) = addend_one + addend_two
                    source "addition" trust authoritative
            }
            observe a(3)
            observe b(4)
            let z = sum(a, b)
        "#;
        let lowered = compile(src).expect("a two-parameter `sum` is reachable and must compile");
        let derived = lowered
            .kb
            .derived_bindings()
            .iter()
            .find(|binding| binding.name == "z")
            .expect("z is derived");
        assert_eq!(derived.value, 7.0, "the user formula ran, not an aggregation");
    }

    /// The call-side half, and the bug this gate exists for. Each keyword here
    /// names a TWO-parameter formula, so the declaration gate allows it (and
    /// `arithmetic.adj` ships exactly that shape for `sum`). A one-argument call
    /// is the WRONG ARITY for it — but `factor` matches `agg` first, so it used
    /// to compile clean and return the slot's aggregate (`z = 3`, the value of
    /// `a`, for `sum`), with `requires nonzero(first)` never evaluated and no
    /// arity error raised.
    ///
    /// Every keyword is exercised, not a representative one: the gate looks the
    /// keyword up by the string [`agg_keyword`] returns, so a wrong string for
    /// any single variant would reopen the hole for that variant alone.
    #[test]
    fn a_wrong_arity_call_cannot_silently_become_an_aggregation() {
        // `min`/`max` are excluded here since FL-11: they are now full runtime
        // built-ins ([`RUNTIME_BUILTIN_FORMULAS`]), reserved at every arity, so
        // a `formula min(first, second) = …` declaration is rejected outright
        // by the gate in `validate_formula` — it never gets far enough to
        // reach the aggregation-shadowing call site this test exercises. See
        // `max_wrong_arity_is_a_clean_error`/`min_wrong_arity_is_a_clean_error`
        // for min/max's own (call-site, not declaration-site) arity coverage.
        for keyword in ["sum", "count", "avg"] {
            let src = format!(
                r#"
                formulabook arith {{
                    formula {keyword}(first, second) = first + second
                        requires nonzero(first)
                        source "arithmetic" trust authoritative
                }}
                observe a(3)
                let z = {keyword}(a)
            "#
            );
            assert!(
                matches!(
                    compile(&src),
                    Err(crate::CompileError::Lower(LowerError::AggregationShadowsFormula {
                        keyword: ref found,
                        ref slot
                    })) if found == keyword && slot == "a"
                ),
                "a wrong-arity `{keyword}` call must not resolve to an aggregation"
            );
        }
    }

    /// [`agg_keyword`] is the inverse of the adapter's `agg_op_from_keyword`,
    /// and the gate above is only as correct as that string. Exhaustive matching
    /// forces an edit when a variant is added, but nothing forces the string to
    /// be RIGHT — and a typo there would silently stop the lookup from matching,
    /// re-opening the hole for that one aggregation with no other test failing.
    /// Pin the round trip.
    #[test]
    fn agg_keyword_round_trips_through_the_adapter() {
        for op in [
            AggOp::Sum,
            AggOp::Count,
            AggOp::Min,
            AggOp::Max,
            AggOp::Avg,
        ] {
            assert_eq!(
                crate::adapter::agg_op_from_keyword(agg_keyword(op)),
                Some(op),
                "{op:?} does not round-trip through its surface keyword"
            );
        }
    }

    /// The same ambiguity reached through a formula body rather than a `let`.
    #[test]
    fn an_aggregation_inside_a_formula_body_is_also_gated() {
        let src = r#"
            formulabook arith {
                formula count(p, q) = p + q
                    requires nonzero(p)
                    source "counting" trust authoritative
                formula outer(x) = count(x)
                    source "outer" trust authoritative
            }
            observe a(3)
            let z = outer(a)
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(
                    LowerError::AggregationShadowsFormula { .. }
                ))
            ),
            "the gate must reach aggregations written inside formula bodies"
        );
    }

    /// The gate is scoped to the actual ambiguity: with no formula of that name
    /// declared, an aggregation still means an aggregation. This is the ordinary
    /// use of `sum(slot)` and it must keep working untouched.
    #[test]
    fn an_unshadowed_aggregation_still_aggregates() {
        let src = r#"
            observe score(2)
            observe score(4)
            let total = sum(score)
        "#;
        let lowered = compile(src).expect("an unshadowed aggregation is legal");
        let derived = lowered
            .kb
            .derived_bindings()
            .iter()
            .find(|binding| binding.name == "total")
            .expect("total is derived");
        assert_eq!(derived.value, 6.0, "sum over the slot, as written");
    }

    /// Two `table` blocks with one name is a collision, not a merge.
    ///
    /// The registry kept the LAST block while every block's rows went into the
    /// KB, and a lookup builds its goal — arity, key column position — from the
    /// winner alone. So a shadowed block whose `columns` differ had its rows
    /// become unreachable rather than tied: wrong arity fails to unify, and a
    /// reordered key column reads a non-numeric cell that selection skips. The
    /// lookup then answered from a subset of the relation and cited it
    /// confidently. Reproduced before this gate: a three-band table plus a
    /// one-row shadowing block with an extra column answered `rogue` at key `0`
    /// for a query of 15 whose correct answer was `mid` at breakpoint `10`.
    ///
    /// This is also what lets the selection-time breakpoint check assume the
    /// enumerated relation IS the declared table.
    #[test]
    fn a_second_table_block_of_the_same_name_is_rejected() {
        let src = r#"
            table band {
                columns min_v, label
                row (0, low) { source "zero band" }
                row (10, mid) { source "ten band" }
                source "framing one"
                locator "https://example.invalid/one"
                trust authoritative
            }
            table band {
                columns min_v, label, extra
                row (0, rogue, x) { source "rogue row" }
                source "framing two"
                locator "https://example.invalid/two"
                trust authoritative
            }
            ? lookup band min_v = 15 mode range give label
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::DuplicateTable { ref table }))
                    if table == "band"
            ),
            "two tables of one name must not silently merge"
        );
    }

    /// A duplicate breakpoint is a table that defines two answers for one
    /// interval. Before this gate, `range` selected the greatest key `<= q` and,
    /// with the key tied, that was whichever row enumeration reached first —
    /// the other row was dropped along with its citation, silently. Verified
    /// end-to-end before the fix: a table with two rows keyed `10` answered
    /// `first_ten` and cited only that row.
    #[test]
    fn duplicate_lookup_breakpoints_are_rejected() {
        let src = r#"
            table band {
                columns min_v, label
                row (0, low) { source "zero band" }
                row (10, first_ten) { source "first ten band" }
                row (10, second_ten) { source "second ten band" }
                source "framing"
                locator "https://example.invalid/spec"
                trust authoritative
            }
            ? lookup band min_v = 12 mode range give label
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(LowerError::LookupDuplicateKey {
                    ref table,
                    ref column,
                    rows,
                })) if table == "band" && column == "min_v" && rows == (1, 2)
            ),
            "two rows sharing a breakpoint must not compile"
        );
    }

    /// The comparison is on VALUE, not on how the literal was written — `10` and
    /// `10.0` are one breakpoint. An `f64` compare would happen to agree here;
    /// the point is that the check uses the exact rational path this codebase
    /// requires of every numeric decision.
    #[test]
    fn duplicate_breakpoints_are_compared_exactly_not_textually() {
        let src = r#"
            table band {
                columns min_v, label
                row (0, low) { source "zero band" }
                row (10, ten_int) { source "ten as int" }
                row (10.0, ten_dec) { source "ten as decimal" }
                source "framing"
                locator "https://example.invalid/spec"
                trust authoritative
            }
            ? lookup band min_v = 12 mode range give label
        "#;
        assert!(
            matches!(
                compile(src),
                Err(crate::CompileError::Lower(
                    LowerError::LookupDuplicateKey { .. }
                ))
            ),
            "`10` and `10.0` are the same breakpoint"
        );
    }

    /// The gate is scoped to genuine duplicates: an ordinary step-function table
    /// with distinct breakpoints still compiles and still brackets downward.
    #[test]
    fn distinct_breakpoints_still_compile() {
        let src = r#"
            table band {
                columns min_v, label
                row (0, low) { source "zero band" }
                row (10, mid) { source "ten band" }
                row (20, high) { source "twenty band" }
                source "framing"
                locator "https://example.invalid/spec"
                trust authoritative
            }
            ? lookup band min_v = 12 mode range give label
        "#;
        assert!(
            compile(src).is_ok(),
            "distinct breakpoints are an ordinary table"
        );
    }

    #[test]
    fn reserved_names_are_sorted_and_unique() {
        let mut sorted = RUNTIME_BUILTIN_FORMULAS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.as_slice(), RUNTIME_BUILTIN_FORMULAS);
    }

    #[test]
    fn duplicate_formula_exports_are_rejected() {
        let src = r#"
            formulabook first {
                formula identity(x) = x source "first" trust authoritative
            }
            formulabook second {
                formula identity(x) = x source "second" trust authoritative
            }
        "#;
        assert!(matches!(
            compile(src),
            Err(crate::CompileError::Lower(LowerError::DuplicateFormula { ref formula }))
                if formula == "identity"
        ));
    }

    #[test]
    fn top_level_formula_query_arity_mismatch_does_not_fall_through() {
        let src = r#"
            formulabook guarded {
                formula quotient(a, b) = a / b
                    source "division definition" trust authoritative
            }
            observe numerator(8)
            ? quotient(numerator)
        "#;
        assert!(matches!(
            compile(src),
            Err(crate::CompileError::Lower(LowerError::FormulaArity {
                ref formula, expected: 2, got: 1
            })) if formula == "quotient"
        ));
    }
}
