//! # The lowering: a checked Warrant model becomes calls on a [`Backend`] (VER04w 8)
//!
//! `lower` walks the body of one model, once, and calls exactly one [`Backend`]
//! method per Warrant form.  It is the *code* half of the agreement argument (8.3):
//! the induction "each operator preserves agreement" needs the lowering to pick the
//! right call with the right argument order, and the three traps of 5.2 are exactly
//! the ways to get that wrong.  Each is dealt with in one place below.
//!
//! ```text
//!   Warrant                       Backend call
//!   bits<N>(k)                    constant(N, k)
//!   a + b      a - b              add  sub
//!   a == b     a != b             eq   ne
//!   a < b  <=  >  >=              ult  ule  ugt  uge        (unsigned)
//!   if c then a else b            mux(c, a, b)
//!   bit_and bit_or bit_xor        and  or  xor
//!   bit_not(a)                    not
//!   shl shr sar (a, n)            shl_const shr_const sar_const (a, min(n, N))
//!   extract<hi,lo>(a)             extract(a, hi, lo)
//!   concat(a, b)                  concat(a, b)             a is the HIGH part
//!   zext<M>(a)  sext<M>(a)        zext(a, M)  sext(a, M)   M is the TARGET width
//!   bit(a, i)                     bit(a, min(i, N))
//!   and or not => on Bool         and  or  not  implies
//!   f(x, y)  (another model)      the body of f, inlined
//! ```
//!
//! ## The three traps (5.2), and where each is closed
//!
//! 1. *A shift count is not always a valid QF_BV constant.*  A count is a `u64`
//!    literal.  The lowering **clamps** it to `N` as a `u64` (`count.min(N)`) and only
//!    then narrows, so `4294967296` (which `as u32` would turn into `0`) and
//!    `18446744073709551615` are both "at least N", never a small number.  A bit
//!    index is clamped the same way.  See [`clamp_count`].
//! 2. *`zext`/`sext` take the target width here and the extra width in `bit-blaster`.*
//!    The lowering passes the **target** to the backend; `to - N` is computed once,
//!    inside the backend, never here.
//! 3. *`concat` puts its first argument high.*  The lowering passes Warrant's `(a, b)`
//!    straight through as `(hi, lo)` and never calls `warrant-ir`'s `sym::concat`,
//!    which takes the low half first.
//!
//! ## Budgets: work, depth, input bits, gates (VER04w 8.4, 12)
//!
//! `max_ands` counts only AND gates, and most Warrant operators are wiring that
//! costs none.  A chain of inlined model calls that quadruples at every level could
//! therefore do exponential work while charging zero ANDs.  So the lowering also
//! counts **one unit per expression node visited, inlined bodies included, checked
//! before the node is lowered**, and keeps **one depth counter for the whole
//! lowering**: it is incremented on entering every node (call boundaries and every
//! node of an inlined body included) and decremented on leaving; an inlined body is
//! never lowered with a fresh counter.  Without that, a straight chain of 70 models
//! that each call the next once would recurse 70 times while visiting a handful of
//! nodes, stay far under the node budget, and eventually overflow the native stack,
//! which aborts the process and cannot be caught.  A breach of either is `W0813`
//! with the detail `"lowering nodes"` or `"lowering depth"`.
//!
//! An aggregate `==` or `if` is one node but up to 1024 backend calls, so each of
//! its leaves costs one further unit of the node budget, and the backend's budget is
//! asked before each.  The lowering charges this itself: a backend may have no budget
//! ([`Backend::check_budget`] defaults to `Ok`), and `Aig::mux` returns early on
//! identical branches without counting anything.
//!
//! No memoization: it is *permitted* (8.4) but does not replace the budget, and not
//! having it keeps the budget tests honest.
//!
//! ## Aggregates: records and tuples (VER04y 3.6)
//!
//! A lowered value is a tree, [`Val`]: one backend value per **leaf**, and an
//! ordered list of children for a record or a tuple.  Its shape ([`crate::shape`])
//! is tracked beside it.  Only `==` and `if` on an aggregate build gates:
//!
//! ```text
//!   Warrant                 lowering                                     gates
//!   R(e1, .., en)  (e1, ..) Agg of the lowered arguments                 none
//!   r.f   t.i               the child at that position                   none
//!   set<f>(r, e)            the children of r with child f replaced      none
//!   a == b                  `eq` per matched leaf, `and` of the results  per leaf
//!   a != b                  `not` of the above                           per leaf
//!   if c then a else b      `mux(c, .., ..)` per matched leaf            per leaf
//!   match                   refused: W0812
//! ```
//!
//! ## The blastable fragment, and what is refused (`W0812`)
//!
//! Parameters and results are `Bool`, `Bits<N>` or a flat-able aggregate of them
//! (depth at most 4, at most 1024 leaf bits).  Everything outside that fragment
//! is refused **by name**, with the model it was found in: `match`, lists,
//! quantifiers, a variant constructor, `to_nat`, a non-literal `to_bits`,
//! multiplication, and every integer, fixed-width, `Bytes` or `Option` value.  An expression the checker would have refused (a mixed-width
//! `+` in a hand-built tree, say) is `W0812` too, with the kind `IllTyped`: the
//! lowering checks every width itself before it calls a backend, so a panic inside
//! `bit-blaster` is unreachable from any tree, not only from checked text.

use std::collections::HashMap;
use std::rc::Rc;

use coding_adventures_warrant_grammar::bits::MAX_BITS_WIDTH;
use coding_adventures_warrant_grammar::checker::CheckedWarrantModule;
use coding_adventures_warrant_grammar::parser::{
    BinaryOp, Declaration, Expression, Literal, ModelDecl, ProjKey, UnaryOp, WarrantFile, Width,
};

use crate::backend::Backend;
use crate::error::{BlastError, BudgetKind};
use crate::shape::{Aggregate, Ty, TypeTable};

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

/// The default and the ceiling of every limit (VER04w 12).  A limit above its
/// ceiling is refused, never clamped, so a caller cannot believe it got more.
pub mod ceilings {
    /// Default `max_ands`: `2^16` AND gates of work.
    pub const DEFAULT_MAX_ANDS: u64 = 1 << 16;
    /// Ceiling of `max_ands`: `ingot4-isa`'s `DEFAULT_MAX_ANDS`, so its step fits.
    pub const MAX_ANDS: u64 = 1 << 20;
    /// Default `max_input_bits` of a `profile hardware` document.
    pub const DEFAULT_MAX_INPUT_BITS: u32 = 64;
    /// Ceiling of `max_input_bits`: Ingot-4 needs 137; 160 is that rounded up to a
    /// multiple of 32.
    pub const MAX_INPUT_BITS: u32 = 160;
    /// Default `max_input_bits` of a `profile machine` document (VER04y 9): an
    /// Ingot-4 micro-architecture step takes 138, an Ingot-8 step about 190.
    pub const DEFAULT_MAX_INPUT_BITS_MACHINE: u32 = 256;
    /// Ceiling of `max_input_bits` for `profile machine`.
    pub const MAX_INPUT_BITS_MACHINE: u32 = 512;
    /// Default and ceiling of `max_lower_nodes`: the evaluator's work budget, so the
    /// circuit never accepts what the evaluator refuses on size.
    pub const MAX_LOWER_NODES: u64 = 1_000_000;
    /// Default and ceiling of the lowering depth: the evaluator's depth limit.
    pub const MAX_LOWER_DEPTH: u32 = 64;
}

/// The two limits the lowering itself enforces (nodes and depth).  The AND-gate
/// budget belongs to the backend ([`Backend::check_budget`]) and the input-bit
/// budget to [`blast_model`], which creates the inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LowerLimits {
    /// One unit per expression node visited, inlined bodies included, and one per
    /// leaf of an aggregate `==` or `if`.
    pub max_nodes: u64,
    /// Depth of the one counter across call boundaries.
    pub max_depth: u32,
}

impl Default for LowerLimits {
    fn default() -> Self {
        Self {
            max_nodes: ceilings::MAX_LOWER_NODES,
            max_depth: ceilings::MAX_LOWER_DEPTH,
        }
    }
}

impl LowerLimits {
    /// Refuse a limit above its ceiling (`W0813`, detail "limit above its ceiling").
    /// A limit of zero is allowed: it simply refuses everything, which a test uses.
    pub fn validate(&self) -> Result<(), BlastError> {
        if self.max_nodes > ceilings::MAX_LOWER_NODES {
            return Err(BlastError::budget("", BudgetKind::LimitAboveCeiling, ceilings::MAX_LOWER_NODES, (0, 0)));
        }
        if self.max_depth > ceilings::MAX_LOWER_DEPTH {
            return Err(BlastError::budget("", BudgetKind::LimitAboveCeiling, u64::from(ceilings::MAX_LOWER_DEPTH), (0, 0)));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Values of the fragment
// ---------------------------------------------------------------------------

/// A lowered value: one backend value per leaf.  `Agg` holds the fields or
/// components in declaration order, shared so that naming a binder is cheap
/// however large the record is.
#[derive(Clone)]
enum Val<V> {
    Leaf(V),
    Agg(Rc<Vec<Val<V>>>),
}

/// A value and the Warrant type it has.  Tracking the type here (a `Bool` is a
/// 1-bit value, but a `Bits<1>` is not a `Bool`) is what lets the lowering refuse
/// an ill-typed tree with an error instead of building a circuit that means
/// something else.
#[derive(Clone)]
struct Typed<V> {
    v: Val<V>,
    ty: Ty,
}

impl<V> Typed<V> {
    fn leaf(v: V, ty: Ty) -> Self {
        Self { v: Val::Leaf(v), ty }
    }

    fn agg(children: Vec<Val<V>>, ty: Ty) -> Self {
        Self {
            v: Val::Agg(Rc::new(children)),
            ty,
        }
    }
}

/// Rebuild a value of type `ty` from its leaves, in layout order.
fn assemble<V: Clone>(ty: &Ty, leaves: &mut std::slice::Iter<'_, V>) -> Option<Val<V>> {
    match ty {
        Ty::Agg(a) => {
            let children = a
                .fields
                .iter()
                .map(|(_, t)| assemble(t, leaves))
                .collect::<Option<Vec<_>>>()?;
            Some(Val::Agg(Rc::new(children)))
        }
        _ => leaves.next().cloned().map(Val::Leaf),
    }
}

/// The leaves of `v` in layout order: the inverse of [`assemble`].
fn flatten<V: Clone>(v: &Val<V>, out: &mut Vec<V>) {
    match v {
        Val::Leaf(leaf) => out.push(leaf.clone()),
        Val::Agg(children) => children.iter().for_each(|c| flatten(c, out)),
    }
}

/// A shift count or a bit index, clamped to `n` **as a `u64`, before any narrowing**
/// (VER04w 4.2, 5.2 trap 1).  Every count of `n` or more has one result, so the clamp
/// loses nothing; the `u32` it returns is therefore `<= n <= 16` and the narrowing
/// cannot fail.  `as u32` would turn `4294967296` into `0`, which is the bug.
///
/// ```text
///   clamp_count(4294967296, 4)            = 4      (as u32 would say 0)
///   clamp_count(18446744073709551615, 4)  = 4
///   clamp_count(3, 4)                     = 3
/// ```
pub fn clamp_count(count: u64, n: u32) -> u32 {
    let clamped = count.min(u64::from(n));
    u32::try_from(clamped).unwrap_or(n)
}

// ---------------------------------------------------------------------------
// The lowering
// ---------------------------------------------------------------------------

/// Lower the model `model` of `file` on the argument values `args`, building into
/// `b`, and return its result, which must be a `Bool` or a `Bits<N>`.
///
/// `args` are one value per input leaf (see [`lower_flat`]); for a model of scalar
/// parameters that is one per parameter.  A model with a record or tuple result
/// has several result leaves: use [`lower_flat`].
pub fn lower<'a, B: Backend>(
    b: &mut B,
    file: &WarrantFile<'a>,
    checked: &CheckedWarrantModule,
    model: &str,
    args: &[B::V],
    limits: LowerLimits,
) -> Result<B::V, BlastError> {
    let out = lower_ports(b, file, checked, model, args, limits, ResultLeaves::One)?;
    out.into_iter()
        .next()
        .ok_or_else(|| BlastError::bad_arguments(model, "the result has no leaf"))
}

/// Lower the model `model` of `file` on one value per input leaf, and return one
/// value per result leaf.
///
/// Leaves are in port order: parameters in declaration order, and within a
/// parameter the fields and components depth first, in declaration order (VER04y
/// 3.6).  This is the shape `hw_proof::Machine::step` wants: `a: &[D::V]` in, a
/// vector of fields out.  The CALLER supplies the input values; the trait has no
/// `input` method because `BvDomain` has none.
///
/// `file` is the document `checked` was made from.  (This is a divergence from the
/// sketch of VER04w 8.2, which passed only `checked`: `CheckedWarrantModule` does
/// not hold the model bodies, and they are the thing being lowered.)
pub fn lower_flat<'a, B: Backend>(
    b: &mut B,
    file: &WarrantFile<'a>,
    checked: &CheckedWarrantModule,
    model: &str,
    args: &[B::V],
    limits: LowerLimits,
) -> Result<Vec<B::V>, BlastError> {
    lower_ports(b, file, checked, model, args, limits, ResultLeaves::Any)
}

/// How many result leaves the caller of [`lower_ports`] can take.
#[derive(PartialEq, Eq)]
enum ResultLeaves {
    One,
    Any,
}

/// The shared body of [`lower`] and [`lower_flat`].  Everything the SIGNATURE alone
/// can refuse (the result's leaf count, the argument count) is refused before a leaf
/// name is built or a node is lowered.
fn lower_ports<'a, B: Backend>(
    b: &mut B,
    file: &WarrantFile<'a>,
    checked: &CheckedWarrantModule,
    model: &str,
    args: &[B::V],
    limits: LowerLimits,
    result: ResultLeaves,
) -> Result<Vec<B::V>, BlastError> {
    limits.validate()?;
    let models = model_table(file);
    let decl = *models
        .get(model)
        .ok_or_else(|| BlastError::unknown_model(model))?;
    let mut types = TypeTable::new(file, &checked.type_aliases);
    let sig = signature(&mut types, checked, decl)?;
    if result == ResultLeaves::One && sig.result.leaf_count() != 1 {
        return Err(BlastError::bad_arguments(model, "the result has more than one leaf; use lower_flat"));
    }
    // Count first: a short argument list must not cost a port name per leaf.
    let want = sig.input_leaf_count();
    if u64::try_from(args.len()).ok() != Some(want) {
        return Err(BlastError::bad_arguments(model, format!("expected {want} arguments, got {}", args.len())));
    }
    let leaves = sig.input_leaves(model)?;
    for (value, leaf) in args.iter().zip(&leaves) {
        if b.width(value) != leaf.width {
            let got = b.width(value);
            return Err(BlastError::bad_arguments(model, format!("argument `{}` has width {got}, the leaf has {} bits", leaf.name, leaf.width)));
        }
    }
    let mut env = HashMap::new();
    let mut rest = args.iter();
    for ((_, ty), param) in sig.params.iter().zip(&decl.params) {
        let v = assemble(ty, &mut rest)
            .ok_or_else(|| BlastError::bad_arguments(model, "too few arguments"))?;
        env.insert(param.name, Typed { v, ty: ty.clone() });
    }
    let mut lowerer = Lowerer {
        b,
        models,
        sigs: HashMap::new(),
        types,
        hardware: file.profile.is_hardware_family(),
        checked,
        limits,
        nodes: 0,
        depth: 0,
        stack: vec![decl.name],
    };
    let body = decl.body.as_ref().ok_or_else(|| BlastError::unknown_model(model))?;
    let out = lowerer.expr(body, &env)?;
    if out.ty != sig.result {
        return Err(BlastError::ill_typed(model, format!("the body has type {}, the model declares {}", out.ty.name(), sig.result.name()), (0, 0)));
    }
    let mut flat = Vec::new();
    flatten(&out.v, &mut flat);
    Ok(flat)
}

/// The blastable signature of a model: parameter names and types, and the result.
pub(crate) struct Signature {
    pub(crate) params: Vec<(String, Ty)>,
    pub(crate) result: Ty,
}

/// One input or output port before it has bits: `name` is `<param>` or
/// `<param>.<path>`, `offset` the flat index of its bit 0 within its parameter.
pub(crate) struct LeafPort {
    pub(crate) name: String,
    pub(crate) width: u32,
    pub(crate) offset: u32,
}

/// Append the ports of a value of type `ty` named `root`.
fn ports_of(model: &str, root: &str, ty: &Ty, out: &mut Vec<LeafPort>) -> Result<(), BlastError> {
    let leaves = ty
        .leaves()
        .map_err(|e| BlastError::not_blastable(model, format!("`{root}`: {e}"), (0, 0)))?;
    let mut offset = 0u32;
    for (path, width) in leaves {
        let name = if path.is_empty() {
            root.to_string()
        } else {
            format!("{root}.{path}")
        };
        out.push(LeafPort {
            name,
            width,
            offset,
        });
        offset += width;
    }
    Ok(())
}

impl Signature {
    /// Total input bits over every parameter, known without building a layout.
    pub(crate) fn input_bits(&self) -> u64 {
        self.params
            .iter()
            .fold(0u64, |sum, (_, ty)| sum.saturating_add(u64::from(ty.width())))
    }

    /// Total input leaves over every parameter, known without naming one.
    pub(crate) fn input_leaf_count(&self) -> u64 {
        self.params
            .iter()
            .fold(0u64, |sum, (_, ty)| sum.saturating_add(u64::from(ty.leaf_count())))
    }

    /// The input ports, in order.
    pub(crate) fn input_leaves(&self, model: &str) -> Result<Vec<LeafPort>, BlastError> {
        let mut out = Vec::new();
        for (name, ty) in &self.params {
            ports_of(model, name, ty, &mut out)?;
        }
        Ok(out)
    }

    /// The output ports: `result`, or `result.<path>` for an aggregate.
    pub(crate) fn output_leaves(&self, model: &str) -> Result<Vec<LeafPort>, BlastError> {
        let mut out = Vec::new();
        ports_of(model, "result", &self.result, &mut out)?;
        Ok(out)
    }
}

/// Every model WITH a body (an alias like `model Nibble = Bits<4>` has none), by name,
/// built once per lowering: a call is then a hash lookup, not a scan of the document.
/// The first declaration of a name wins, as a linear scan would have it.
fn model_table<'x, 'a>(file: &'x WarrantFile<'a>) -> HashMap<&'a str, &'x ModelDecl<'a>> {
    let mut table = HashMap::new();
    for d in &file.declarations {
        if let Declaration::Model(m) = d {
            if m.body.is_some() {
                table.entry(m.name).or_insert(m);
            }
        }
    }
    table
}

/// The signature of `decl` from the checker's types, or `W0812` naming the parameter
/// or the result (and the field) that leaves the fragment.
pub(crate) fn signature(
    types: &mut TypeTable<'_, '_>,
    checked: &CheckedWarrantModule,
    decl: &ModelDecl<'_>,
) -> Result<Signature, BlastError> {
    let model = decl.name;
    let info = checked
        .models
        .get(model)
        .ok_or_else(|| BlastError::unknown_model(model))?;
    if info.params.len() != decl.params.len() {
        return Err(BlastError::bad_arguments(
            model,
            "the checked module and the document disagree about the parameters",
        ));
    }
    let refuse = |what: String| BlastError::not_blastable(model, what, (0, 0));
    let mut params = Vec::with_capacity(info.params.len());
    for (name, t) in &info.params {
        let ty = types
            .resolve(t)
            .map_err(|e| refuse(format!("parameter `{name}`{e}")))?;
        params.push((name.clone(), ty));
    }
    let result = types
        .resolve(&info.target_type)
        .map_err(|e| refuse(format!("the result{e}")))?;
    Ok(Signature { params, result })
}

struct Lowerer<'x, 'a, B: Backend> {
    b: &'x mut B,
    /// The models with bodies, by name (see `model_table`).
    models: HashMap<&'a str, &'x ModelDecl<'a>>,
    /// Signatures already derived, so an inlined call does not rebuild its own.
    sigs: HashMap<&'a str, Rc<Signature>>,
    /// The shapes of the document's records.
    types: TypeTable<'x, 'a>,
    /// Is the document of the hardware family?  `set` is a built-in only there.
    hardware: bool,
    checked: &'x CheckedWarrantModule,
    limits: LowerLimits,
    /// Expression nodes visited (inlined bodies included) and aggregate leaves
    /// compared or selected so far.
    nodes: u64,
    /// The one depth counter, across call boundaries.
    depth: u32,
    /// The models being lowered, innermost last (for diagnostics).
    stack: Vec<&'a str>,
}

type Env<'a, V> = HashMap<&'a str, Typed<V>>;

impl<'x, 'a, B: Backend> Lowerer<'x, 'a, B> {
    fn model(&self) -> &str {
        self.stack.last().copied().unwrap_or("")
    }

    fn not_blastable(&self, what: impl AsRef<str>, span: (usize, usize)) -> BlastError {
        BlastError::not_blastable(self.model(), what, span)
    }

    fn ill_typed(&self, what: impl AsRef<str>, span: (usize, usize)) -> BlastError {
        BlastError::ill_typed(self.model(), what, span)
    }

    /// Charge one unit of the node budget.
    fn charge_node(&mut self, span: (usize, usize)) -> Result<(), BlastError> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > self.limits.max_nodes {
            return Err(BlastError::budget(self.model(), BudgetKind::LoweringNodes, self.limits.max_nodes, span));
        }
        Ok(())
    }

    /// Ask the backend whether its own (gate) budget is still intact, and name the
    /// model and span in its refusal.
    fn check_backend(&self, span: (usize, usize)) -> Result<(), BlastError> {
        self.b.check_budget().map_err(|mut err| {
            if err.model.is_empty() {
                err.model = self.model().to_string();
            }
            if err.span == (0, 0) {
                err.span = span;
            }
            err
        })
    }

    /// Charge one leaf of an aggregate `==` or `if`, before its backend call.  One
    /// such node does up to 1024 of them, so the node itself is not a fair price;
    /// and the charge is made HERE so that it holds for a backend with no budget of
    /// its own, or one that simplifies a call away without counting it.
    fn charge_leaf(&mut self, span: (usize, usize)) -> Result<(), BlastError> {
        self.charge_node(span)?;
        self.check_backend(span)
    }

    /// Charge one node and one level of depth, before the node is lowered.
    fn enter(&mut self, span: (usize, usize)) -> Result<(), BlastError> {
        self.charge_node(span)?;
        if self.depth >= self.limits.max_depth {
            return Err(BlastError::budget(self.model(), BudgetKind::LoweringDepth, u64::from(self.limits.max_depth), span));
        }
        self.depth += 1;
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Lower one expression node: charge it, lower it, then ask the backend whether
    /// its own (gate) budget is still intact.
    fn expr(&mut self, e: &'x Expression<'a>, env: &Env<'a, B::V>) -> Result<Typed<B::V>, BlastError> {
        let span = span_of(e);
        self.enter(span)?;
        let result = self.expr_inner(e, env, span);
        self.leave();
        let value = result?;
        self.check_backend(span)?;
        Ok(value)
    }

    fn expr_inner(
        &mut self,
        e: &'x Expression<'a>,
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        match e {
            Expression::Grouped { inner, .. } => self.expr(inner, env),
            Expression::Literal { lit: Literal::Bool(v), .. } => Ok(Typed::leaf(self.b.constant(1, u32::from(*v)), Ty::Bool)),
            Expression::Literal { .. } => Err(self.not_blastable("an integer or byte literal outside a static position", span)),
            Expression::Reference { name, widths, args, .. } => self.reference(&name.segments, widths, args.as_deref(), env, span),
            Expression::Unary { op: UnaryOp::Not, operand, .. } => {
                let a = self.expr(operand, env)?;
                let a = self.need_bool(&a, "not", span)?;
                Ok(Typed::leaf(self.b.not(&a), Ty::Bool))
            }
            Expression::Unary { op: UnaryOp::Neg, .. } => Err(self.not_blastable("negation", span)),
            Expression::Binary { op: BinaryOp::Mul, .. } => {
                // Named before either operand is lowered, so the message says why.
                Err(self.not_blastable("multiplication", span))
            }
            Expression::Binary { op, left, right, .. } => {
                let l = self.expr(left, env)?;
                let r = self.expr(right, env)?;
                self.binary(*op, l, r, span)
            }
            Expression::Conditional { condition, then_branch, else_branch, .. } => {
                let c = self.expr(condition, env)?;
                let c = self.need_bool(&c, "if", span)?;
                let t = self.expr(then_branch, env)?;
                let f = self.expr(else_branch, env)?;
                if t.ty != f.ty {
                    return Err(self.ill_typed(format!("the arms of `if` have types {} and {}", t.ty.name(), f.ty.name()), span));
                }
                let v = self.mux_leaves(&c, &t.v, &f.v, span)?;
                Ok(Typed { v, ty: t.ty })
            }
            Expression::Match { .. } => Err(self.not_blastable("match", span)),
            Expression::Quantified { .. } => Err(self.not_blastable("a quantifier", span)),
            Expression::List { .. } => Err(self.not_blastable("a list literal", span)),
            Expression::Tuple { elements, .. } => {
                if elements.len() > 8 {
                    return Err(self.not_blastable("a tuple of more than 8 components", span));
                }
                let mut fields = Vec::with_capacity(elements.len());
                let mut children = Vec::with_capacity(elements.len());
                for (i, element) in elements.iter().enumerate() {
                    let value = self.expr(element, env)?;
                    fields.push((i.to_string(), value.ty));
                    children.push(value.v);
                }
                let ty = Ty::aggregate(None, fields)
                    .map_err(|e| self.not_blastable(format!("a tuple with {e}"), span))?;
                Ok(Typed::agg(children, ty))
            }
            Expression::Project { base, key, .. } => {
                let base = self.expr(base, env)?;
                self.project(base, *key, span)
            }
        }
    }

    // ---- aggregates ------------------------------------------------------------

    /// The position of `key` in the aggregate type of a value.
    fn position(
        &self,
        ty: &Ty,
        key: ProjKey<'_>,
        span: (usize, usize),
    ) -> Result<(Rc<Aggregate>, usize), BlastError> {
        let Ty::Agg(a) = ty else {
            return Err(self.ill_typed(format!("{} has no fields", ty.name()), span));
        };
        let found = match key {
            ProjKey::Index(i) if a.name.is_none() => (i < a.fields.len()).then_some(i),
            ProjKey::Field(f) if a.name.is_some() => a.fields.iter().position(|(n, _)| n == f),
            _ => None,
        };
        match found {
            Some(i) => Ok((Rc::clone(a), i)),
            None => Err(self.ill_typed(format!("{} has no such component", ty.name()), span)),
        }
    }

    /// `base.f` / `base.0`: the child at that position.  No gates.
    fn project(
        &mut self,
        base: Typed<B::V>,
        key: ProjKey<'_>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        let (a, i) = self.position(&base.ty, key, span)?;
        match &base.v {
            Val::Agg(children) => match (children.get(i), a.fields.get(i)) {
                (Some(v), Some((_, ty))) => Ok(Typed {
                    v: v.clone(),
                    ty: ty.clone(),
                }),
                _ => Err(self.ill_typed("a value that does not match its type", span)),
            },
            Val::Leaf(_) => Err(self.ill_typed("a value that does not match its type", span)),
        }
    }

    /// `if c then t else f`, leaf by leaf.  The two trees have one shape (the caller
    /// compared their types).  Each leaf of an aggregate is charged; a scalar `if`
    /// is already paid for by its node.
    fn mux_leaves(
        &mut self,
        c: &B::V,
        t: &Val<B::V>,
        f: &Val<B::V>,
        span: (usize, usize),
    ) -> Result<Val<B::V>, BlastError> {
        match (t, f) {
            (Val::Leaf(t), Val::Leaf(f)) => Ok(Val::Leaf(self.b.mux(c, t, f))),
            (Val::Agg(t), Val::Agg(f)) if t.len() == f.len() => {
                let mut out = Vec::with_capacity(t.len());
                for (t, f) in t.iter().zip(f.iter()) {
                    if matches!(t, Val::Leaf(_)) {
                        self.charge_leaf(span)?;
                    }
                    out.push(self.mux_leaves(c, t, f, span)?);
                }
                Ok(Val::Agg(Rc::new(out)))
            }
            _ => Err(self.ill_typed("the arms of `if` do not have one shape", span)),
        }
    }

    /// `l == r`: `eq` on each matched leaf (XNOR for a `Bool`), and the `and` of the
    /// results.
    ///
    /// ```text
    ///   St(pc: 3, cy: T) == St(pc: 3, cy: F)   =   eq(3, 3) and eq(T, F)   =   F
    /// ```
    fn eq_leaves(
        &mut self,
        l: &Val<B::V>,
        r: &Val<B::V>,
        span: (usize, usize),
    ) -> Result<B::V, BlastError> {
        let (mut ls, mut rs) = (Vec::new(), Vec::new());
        flatten(l, &mut ls);
        flatten(r, &mut rs);
        if ls.len() != rs.len() {
            return Err(self.ill_typed("`==` operands do not have one shape", span));
        }
        let mut all: Option<B::V> = None;
        for (l, r) in ls.iter().zip(&rs) {
            self.charge_leaf(span)?;
            let same = self.b.eq(l, r);
            all = Some(match all {
                Some(acc) => self.b.and(&acc, &same),
                None => same,
            });
        }
        all.ok_or_else(|| self.ill_typed("`==` on a value with no leaves", span))
    }

    /// The one-bit leaf of a `Bool`, or an `IllTyped` error.
    fn need_bool(
        &self,
        a: &Typed<B::V>,
        what: &str,
        span: (usize, usize),
    ) -> Result<B::V, BlastError> {
        match (&a.ty, &a.v) {
            (Ty::Bool, Val::Leaf(v)) => Ok(v.clone()),
            _ => Err(self.ill_typed(format!("`{what}` needs a Bool, found {}", a.ty.name()), span)),
        }
    }

    /// Two operands of one `Bits` width, or an `IllTyped` error (the width check the
    /// checker did, repeated here so no backend assertion can fire).
    #[allow(clippy::type_complexity)]
    fn same_bits(
        &self,
        what: &str,
        l: &Typed<B::V>,
        r: &Typed<B::V>,
        span: (usize, usize),
    ) -> Result<(u32, B::V, B::V), BlastError> {
        match (&l.ty, &l.v, &r.ty, &r.v) {
            (Ty::Bits(a), Val::Leaf(x), Ty::Bits(b), Val::Leaf(y)) if a == b => {
                Ok((*a, x.clone(), y.clone()))
            }
            _ => Err(self.ill_typed(format!("`{what}` needs two Bits of one width, found {} and {}", l.ty.name(), r.ty.name()), span)),
        }
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        l: Typed<B::V>,
        r: Typed<B::V>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        let bool_of = |v: B::V| Typed::leaf(v, Ty::Bool);
        match op {
            BinaryOp::And | BinaryOp::Or | BinaryOp::Implies => {
                let a = self.need_bool(&l, "and/or/=>", span)?;
                let c = self.need_bool(&r, "and/or/=>", span)?;
                Ok(match op {
                    BinaryOp::And => bool_of(self.b.and(&a, &c)),
                    BinaryOp::Or => bool_of(self.b.or(&a, &c)),
                    _ => bool_of(self.b.implies(&a, &c)?),
                })
            }
            BinaryOp::Eq | BinaryOp::NotEq => {
                // `Bool == Bool` is XNOR, which is `eq` on 1-bit values.
                if l.ty != r.ty {
                    return Err(self.ill_typed(format!("`==` needs one type, found {} and {}", l.ty.name(), r.ty.name()), span));
                }
                let eq = op == BinaryOp::Eq;
                match (&l.v, &r.v) {
                    (Val::Leaf(a), Val::Leaf(c)) => Ok(if eq {
                        bool_of(self.b.eq(a, c))
                    } else {
                        bool_of(self.b.ne(a, c)?)
                    }),
                    _ => {
                        let all = self.eq_leaves(&l.v, &r.v, span)?;
                        Ok(if eq {
                            bool_of(all)
                        } else {
                            bool_of(self.b.not(&all))
                        })
                    }
                }
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                let (_, a, c) = self.same_bits("comparison", &l, &r, span)?;
                Ok(match op {
                    BinaryOp::Lt => bool_of(self.b.ult(&a, &c)),
                    BinaryOp::Le => bool_of(self.b.ule(&a, &c)?),
                    BinaryOp::Gt => bool_of(self.b.ugt(&a, &c)?),
                    _ => bool_of(self.b.uge(&a, &c)?),
                })
            }
            BinaryOp::Add | BinaryOp::Sub => {
                let (n, a, c) = self.same_bits("+/-", &l, &r, span)?;
                let v = if op == BinaryOp::Add {
                    self.b.add(&a, &c)
                } else {
                    self.b.sub(&a, &c)
                };
                Ok(Typed::leaf(v, Ty::Bits(n)))
            }
            BinaryOp::Mul => Err(self.not_blastable("multiplication", span)), // unreachable: refused in `expr_inner`
        }
    }

    // ---- references: binders, built-ins, and inlined model calls -------------

    fn reference(
        &mut self,
        segments: &[&'a str],
        widths: &[Width<'a>],
        args: Option<&'x [Expression<'a>]>,
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        // `r.f.g` with a binder head is projection (VER04j 4.3).
        if segments.len() >= 2 {
            let head = env.get(segments[0]);
            let (Some(head), None, true) = (head, args, widths.is_empty()) else {
                return Err(self.not_blastable("a qualified name", span));
            };
            let mut value = head.clone();
            for seg in &segments[1..] {
                value = self.project(value, ProjKey::Field(seg), span)?;
            }
            return Ok(value);
        }
        let [name] = segments else {
            return Err(self.not_blastable("a qualified name", span));
        };
        let Some(args) = args else {
            // A bare name is a binder (a parameter); a name with static arguments but
            // no call is nothing the fragment has.
            if !widths.is_empty() {
                return Err(self.not_blastable(format!("`{name}` with static arguments and no call"), span));
            }
            return env
                .get(name)
                .cloned()
                .ok_or_else(|| self.not_blastable(format!("the name `{name}`"), span));
        };
        // A record constructor, before any built-in, as the evaluator reads it.
        if let Some(ty) = self.types.record(name) {
            let ty =
                ty.map_err(|e| self.not_blastable(format!("the record `{name}`{e}"), span))?;
            return self.construct(name, ty, widths, args, env, span);
        }
        if let Some(v) = self.builtin(name, widths, args, env, span)? {
            return Ok(v);
        }
        if self.models.contains_key(name) {
            if !widths.is_empty() {
                return Err(self.ill_typed(format!("the model `{name}` takes no static argument"), span));
            }
            return self.call(name, args, env, span);
        }
        Err(self.not_blastable(format!("the call `{name}(..)`"), span))
    }

    /// `R(e1, ..., en)`: the arguments in field order.  No gates.
    fn construct(
        &mut self,
        name: &str,
        ty: Ty,
        widths: &[Width<'a>],
        args: &'x [Expression<'a>],
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        let Ty::Agg(a) = &ty else {
            return Err(self.ill_typed(format!("`{name}` is not a record"), span));
        };
        self.static_count(name, widths, 0, span)?;
        self.arity(name, args, a.fields.len(), span)?;
        let mut children = Vec::with_capacity(args.len());
        for (arg, (field, want)) in args.iter().zip(&a.fields) {
            let value = self.expr(arg, env)?;
            if value.ty != *want {
                return Err(self.ill_typed(format!("field `{field}` of `{name}` has type {}, given {}", want.name(), value.ty.name()), span));
            }
            children.push(value.v);
        }
        Ok(Typed::agg(children, ty.clone()))
    }

    /// `set<f>(r, e)`: `r` with field (or component) `f` replaced by `e`.  No gates.
    fn set(
        &mut self,
        widths: &[Width<'a>],
        args: &'x [Expression<'a>],
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        self.static_count("set", widths, 1, span)?;
        self.arity("set", args, 2, span)?;
        let base = self.expr(&args[0], env)?;
        let value = self.expr(&args[1], env)?;
        let key = match widths.first() {
            Some(Width::Named(field)) => ProjKey::Field(field),
            Some(Width::Literal(i)) => ProjKey::Index(usize::try_from(*i).unwrap_or(usize::MAX)),
            None => return Err(self.ill_typed("`set` needs a field", span)),
        };
        let (a, i) = self.position(&base.ty, key, span)?;
        let mismatch = a.fields.get(i).is_none_or(|(_, ty)| *ty != value.ty);
        if mismatch {
            return Err(self.ill_typed(format!("`set` given {} for a field of another type", value.ty.name()), span));
        }
        let Val::Agg(children) = &base.v else {
            return Err(self.ill_typed("a value that does not match its type", span));
        };
        let mut children = children.as_ref().clone();
        match children.get_mut(i) {
            Some(child) => *child = value.v,
            None => return Err(self.ill_typed("a value that does not match its type", span)),
        }
        Ok(Typed::agg(children, base.ty))
    }

    /// Inline a call to another model: evaluate the arguments in the caller's scope,
    /// bind them in a fresh environment, and lower the callee's body with the SAME
    /// node and depth counters.
    fn call(
        &mut self,
        name: &'a str,
        args: &'x [Expression<'a>],
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Typed<B::V>, BlastError> {
        let decl = *self.models.get(name).ok_or_else(|| BlastError::unknown_model(name))?;
        let sig = match self.sigs.get(decl.name) {
            Some(s) => Rc::clone(s),
            None => {
                let s = Rc::new(signature(&mut self.types, self.checked, decl)?);
                self.sigs.insert(decl.name, Rc::clone(&s));
                s
            }
        };
        if args.len() != sig.params.len() {
            return Err(self.ill_typed(format!("`{name}` takes {} arguments, given {}", sig.params.len(), args.len()), span));
        }
        let mut callee_env: Env<'a, B::V> = HashMap::new();
        for ((arg, (pname, pty)), param) in args.iter().zip(&sig.params).zip(&decl.params) {
            let value = self.expr(arg, env)?;
            if value.ty != *pty {
                return Err(self.ill_typed(format!("argument for `{pname}` of `{name}` has type {}, expected {}", value.ty.name(), pty.name()), span));
            }
            callee_env.insert(param.name, value);
        }
        let body = decl.body.as_ref().ok_or_else(|| BlastError::unknown_model(name))?;
        self.stack.push(decl.name);
        let out = self.expr(body, &callee_env);
        self.stack.pop();
        let out = out?;
        if out.ty != sig.result {
            return Err(self.ill_typed(format!("the body of `{name}` has type {}, it declares {}", out.ty.name(), sig.result.name()), span));
        }
        Ok(out)
    }

    // ---- static positions: literals that are not values ----------------------

    /// Charge a literal argument as the node it is (the evaluator charges it too).
    fn literal_node(&mut self, e: &Expression<'a>) -> Result<(), BlastError> {
        self.enter(span_of(e))?;
        self.leave();
        Ok(())
    }

    /// A shift count, bit index or `bits<N>(k)` operand: a non-negative integer
    /// literal, as a `u64` (never narrowed here).
    fn literal_u64(&mut self, e: &Expression<'a>, what: &str) -> Result<u64, BlastError> {
        self.literal_node(e)?;
        match strip_groups(e) {
            Expression::Literal { lit: Literal::Int(n) | Literal::U64(n), .. } => Ok(*n),
            Expression::Literal { lit: Literal::U8(n), .. } => Ok(u64::from(*n)),
            other => Err(self.not_blastable(format!("{what} that is not an integer literal"), span_of(other))),
        }
    }

    /// The `i128` value of a constant integer expression (`to_bits<N>(x)` only).
    fn literal_i128(&mut self, e: &Expression<'a>) -> Result<i128, BlastError> {
        self.literal_node(e)?;
        const_int(e).ok_or_else(|| self.not_blastable("`to_bits` of a non-literal", span_of(e)))
    }

    /// A written static argument: a literal, range-checked on its `u64` before it is
    /// narrowed, in `lo..=hi`.
    fn static_arg(
        &self,
        widths: &[Width<'a>],
        i: usize,
        lo: u32,
        hi: u32,
        what: &str,
        span: (usize, usize),
    ) -> Result<u32, BlastError> {
        match widths.get(i) {
            Some(Width::Literal(n)) if (u64::from(lo)..=u64::from(hi)).contains(n) => {
                u32::try_from(*n).map_err(|_| self.ill_typed(format!("{what} does not fit"), span))
            }
            Some(Width::Literal(n)) => Err(self.ill_typed(format!("{what} {n} is outside {lo}..={hi}"), span)),
            _ => Err(self.ill_typed(format!("{what} must be an integer literal"), span)),
        }
    }

    fn arity(&self, name: &str, args: &[Expression<'a>], n: usize, span: (usize, usize)) -> Result<(), BlastError> {
        if args.len() == n {
            Ok(())
        } else {
            Err(self.ill_typed(format!("`{name}` takes {n} operands, given {}", args.len()), span))
        }
    }

    fn static_count(&self, name: &str, widths: &[Width<'a>], n: usize, span: (usize, usize)) -> Result<(), BlastError> {
        if widths.len() == n {
            Ok(())
        } else {
            Err(self.ill_typed(format!("`{name}` takes {n} static arguments, given {}", widths.len()), span))
        }
    }

    fn bits_operand(
        &self,
        name: &str,
        a: &Typed<B::V>,
        span: (usize, usize),
    ) -> Result<(u32, B::V), BlastError> {
        match (&a.ty, &a.v) {
            (Ty::Bits(n), Val::Leaf(v)) => Ok((*n, v.clone())),
            _ => Err(self.ill_typed(format!("`{name}` needs a Bits operand, found {}", a.ty.name()), span)),
        }
    }

    /// The Warrant built-ins of the hardware profile (VER04w 3.5).  `Ok(None)` means
    /// `name` is not one of them.
    fn builtin(
        &mut self,
        name: &str,
        widths: &[Width<'a>],
        args: &'x [Expression<'a>],
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Option<Typed<B::V>>, BlastError> {
        let value = match name {
            // set<f>(r, e): the hardware family only; elsewhere `set` is a model name.
            "set" if self.hardware => self.set(widths, args, env, span)?,
            // bits<N>(k): the literal k, 0 <= k < 2^N.
            "bits" => {
                self.static_count(name, widths, 1, span)?;
                self.arity(name, args, 1, span)?;
                let n = self.static_arg(widths, 0, 1, MAX_BITS_WIDTH, "a width", span)?;
                let k = self.literal_u64(&args[0], "the value of `bits<N>(k)`")?;
                // range-check as a u64 against 2^N before narrowing
                let k = match u32::try_from(k) {
                    Ok(k) if u64::from(k) < (1u64 << n) => k,
                    _ => return Err(self.ill_typed(format!("literal {k} is outside 0..2^{n}"), span)),
                };
                Typed::leaf(self.b.constant(n, k), Ty::Bits(n))
            }
            // to_bits<N>(x): a literal x modulo 2^N, Euclidean.  Not blastable otherwise.
            "to_bits" => {
                self.static_count(name, widths, 1, span)?;
                self.arity(name, args, 1, span)?;
                let n = self.static_arg(widths, 0, 1, MAX_BITS_WIDTH, "a width", span)?;
                let x = self.literal_i128(&args[0])?;
                let reduced = x.rem_euclid(1i128 << n);
                // 0 <= reduced < 2^16: the narrowing is exact
                let k = u32::try_from(reduced).map_err(|_| self.ill_typed("to_bits overflow", span))?;
                Typed::leaf(self.b.constant(n, k), Ty::Bits(n))
            }
            "to_nat" => return Err(self.not_blastable("`to_nat` (it yields a Nat)", span)),
            "extract" => {
                self.static_count(name, widths, 2, span)?;
                self.arity(name, args, 1, span)?;
                let hi = self.static_arg(widths, 0, 0, MAX_BITS_WIDTH - 1, "an `extract` bound", span)?;
                let lo = self.static_arg(widths, 1, 0, MAX_BITS_WIDTH - 1, "an `extract` bound", span)?;
                let a = self.expr(&args[0], env)?;
                let (n, a) = self.bits_operand(name, &a, span)?;
                if lo > hi || hi >= n {
                    return Err(self.ill_typed(format!("extract<{hi},{lo}> of Bits<{n}>"), span));
                }
                Typed::leaf(self.b.extract(&a, hi, lo)?, Ty::Bits(hi - lo + 1))
            }
            // concat(a, b): a is the HIGH part (5.2 trap 3), passed straight through.
            "concat" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let hi = self.expr(&args[0], env)?;
                let lo = self.expr(&args[1], env)?;
                let (a, hi) = self.bits_operand(name, &hi, span)?;
                let (c, lo) = self.bits_operand(name, &lo, span)?;
                if a + c > MAX_BITS_WIDTH {
                    return Err(self.ill_typed(format!("concat to {} bits", a + c), span));
                }
                Typed::leaf(self.b.concat(&hi, &lo), Ty::Bits(a + c))
            }
            // zext<M> / sext<M>: M is the TARGET width (5.2 trap 2).
            "zext" | "sext" => {
                self.static_count(name, widths, 1, span)?;
                self.arity(name, args, 1, span)?;
                let m = self.static_arg(widths, 0, 1, MAX_BITS_WIDTH, "a target width", span)?;
                let a = self.expr(&args[0], env)?;
                let (n, a) = self.bits_operand(name, &a, span)?;
                if m < n {
                    return Err(self.ill_typed(format!("{name}<{m}> narrows Bits<{n}>"), span));
                }
                let v = if name == "zext" {
                    self.b.zext(&a, m)?
                } else {
                    self.b.sext(&a, m)?
                };
                Typed::leaf(v, Ty::Bits(m))
            }
            "bit_and" | "bit_or" | "bit_xor" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let l = self.expr(&args[0], env)?;
                let r = self.expr(&args[1], env)?;
                let (n, l, r) = self.same_bits(name, &l, &r, span)?;
                let v = match name {
                    "bit_and" => self.b.and(&l, &r),
                    "bit_or" => self.b.or(&l, &r),
                    _ => self.b.xor(&l, &r),
                };
                Typed::leaf(v, Ty::Bits(n))
            }
            "bit_not" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 1, span)?;
                let a = self.expr(&args[0], env)?;
                let (n, a) = self.bits_operand(name, &a, span)?;
                Typed::leaf(self.b.not(&a), Ty::Bits(n))
            }
            // shl / shr / sar (a, n): n is a literal; clamp it as a u64 FIRST (5.2 trap 1).
            "shl" | "shr" | "sar" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let a = self.expr(&args[0], env)?;
                let (n, a) = self.bits_operand(name, &a, span)?;
                let count = self.literal_u64(&args[1], "a shift count")?;
                let k = clamp_count(count, n);
                let v = match name {
                    "shl" => self.b.shl_const(&a, k)?,
                    "shr" => self.b.shr_const(&a, k)?,
                    _ => self.b.sar_const(&a, k)?,
                };
                Typed::leaf(v, Ty::Bits(n))
            }
            "bit" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let a = self.expr(&args[0], env)?;
                let (n, a) = self.bits_operand(name, &a, span)?;
                let index = self.literal_u64(&args[1], "a bit index")?;
                Typed::leaf(self.b.bit(&a, clamp_count(index, n))?, Ty::Bool)
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}

/// Look through `( ... )`.
fn strip_groups<'x, 'a>(mut e: &'x Expression<'a>) -> &'x Expression<'a> {
    while let Expression::Grouped { inner, .. } = e {
        e = inner;
    }
    e
}

/// The value of a constant integer expression: an UNSUFFIXED integer literal,
/// possibly negated and parenthesised (VER04w 5.1, "literal x only").
///
/// A suffixed literal (`200u8`, `-128i8`) is deliberately not accepted: the
/// evaluator wraps a fixed-width negation (`-(-128i8)` is `-128i8`), and this
/// function negates in `i128`, so the two would disagree.  Refusing the typed forms
/// is cheaper than reimplementing every wrap rule, and it is W0812, not a silent
/// wrong answer.
fn const_int(e: &Expression<'_>) -> Option<i128> {
    match strip_groups(e) {
        Expression::Literal { lit: Literal::Int(n), .. } => Some(i128::from(*n)),
        Expression::Unary { op: UnaryOp::Neg, operand, .. } => const_int(operand)?.checked_neg(),
        _ => None,
    }
}

fn span_of(e: &Expression<'_>) -> (usize, usize) {
    match e {
        Expression::Quantified { span, .. }
        | Expression::Conditional { span, .. }
        | Expression::Match { span, .. }
        | Expression::Binary { span, .. }
        | Expression::Unary { span, .. }
        | Expression::Literal { span, .. }
        | Expression::List { span, .. }
        | Expression::Reference { span, .. }
        | Expression::Grouped { span, .. }
        | Expression::Tuple { span, .. }
        | Expression::Project { span, .. } => *span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_never_truncates() {
        assert_eq!(clamp_count(4_294_967_296, 4), 4);
        assert_eq!(clamp_count(u64::MAX, 4), 4);
        assert_eq!(clamp_count(3, 4), 3);
        assert_eq!(clamp_count(0, 4), 0);
        assert_eq!(clamp_count(4, 4), 4);
        assert_eq!(clamp_count(17, 16), 16);
    }

    #[test]
    fn limits_above_the_ceiling_are_refused_not_clamped() {
        assert!(LowerLimits::default().validate().is_ok());
        let nodes = LowerLimits { max_nodes: ceilings::MAX_LOWER_NODES + 1, ..Default::default() };
        assert_eq!(nodes.validate().unwrap_err().budget_detail(), Some("limit above its ceiling"));
        let depth = LowerLimits { max_depth: ceilings::MAX_LOWER_DEPTH + 1, ..Default::default() };
        assert_eq!(depth.validate().unwrap_err().budget_detail(), Some("limit above its ceiling"));
    }
}
