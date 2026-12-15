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
//! No memoization: it is *permitted* (8.4) but does not replace the budget, and not
//! having it keeps the budget tests honest.
//!
//! ## The blastable fragment, and what is refused (`W0812`)
//!
//! Parameters and results are `Bool` or `Bits<N>`.  Everything outside that fragment
//! is refused **by name**, with the model it was found in: `match`, tuples,
//! projections, lists, quantifiers, a record or variant constructor, `to_nat`, a
//! non-literal `to_bits`, multiplication, and every integer, fixed-width, `Bytes`
//! or `Option` value.  An expression the checker would have refused (a mixed-width
//! `+` in a hand-built tree, say) is `W0812` too, with the kind `IllTyped`: the
//! lowering checks every width itself before it calls a backend, so a panic inside
//! `bit-blaster` is unreachable from any tree, not only from checked text.

use std::collections::HashMap;

use coding_adventures_warrant_grammar::bits::MAX_BITS_WIDTH;
use coding_adventures_warrant_grammar::checker::{CheckedWarrantModule, Type};
use coding_adventures_warrant_grammar::parser::{
    BinaryOp, Declaration, Expression, Literal, ModelDecl, UnaryOp, WarrantFile, Width,
};

use crate::backend::Backend;
use crate::error::{BlastError, BudgetKind};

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
    /// Default `max_input_bits`.
    pub const DEFAULT_MAX_INPUT_BITS: u32 = 64;
    /// Ceiling of `max_input_bits`: Ingot-4 needs 137; 160 is that rounded up to a
    /// multiple of 32.
    pub const MAX_INPUT_BITS: u32 = 160;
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
    /// One unit per expression node visited, inlined bodies included.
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
            return Err(BlastError::budget(
                "",
                BudgetKind::LimitAboveCeiling,
                ceilings::MAX_LOWER_NODES,
                (0, 0),
            ));
        }
        if self.max_depth > ceilings::MAX_LOWER_DEPTH {
            return Err(BlastError::budget(
                "",
                BudgetKind::LimitAboveCeiling,
                u64::from(ceilings::MAX_LOWER_DEPTH),
                (0, 0),
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Types and values of the fragment
// ---------------------------------------------------------------------------

/// The two types of the blastable fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ty {
    Bool,
    Bits(u32),
}

impl Ty {
    pub(crate) fn width(self) -> u32 {
        match self {
            Ty::Bool => 1,
            Ty::Bits(n) => n,
        }
    }

    fn name(self) -> String {
        match self {
            Ty::Bool => "Bool".to_string(),
            Ty::Bits(n) => format!("Bits<{n}>"),
        }
    }
}

/// A lowered value: the backend's value and the Warrant type it has.  Tracking the
/// type here (a `Bool` is a 1-bit value, but a `Bits<1>` is not a `Bool`) is what
/// lets the lowering refuse an ill-typed tree with an error instead of building a
/// circuit that means something else.
#[derive(Clone)]
struct Val<V> {
    v: V,
    ty: Ty,
}

/// The `Ty` of a checked type, or why it is outside the fragment.
fn ty_of(model: &str, what: &str, t: &Type) -> Result<Ty, BlastError> {
    match t {
        Type::Bool => Ok(Ty::Bool),
        Type::Bits(n) if (1..=MAX_BITS_WIDTH).contains(n) => Ok(Ty::Bits(*n)),
        Type::Bits(n) => Err(BlastError::ill_typed(
            model,
            format!("{what} has width {n}, outside 1..={MAX_BITS_WIDTH}"),
            (0, 0),
        )),
        other => Err(BlastError::not_blastable(
            model,
            format!("{what} of type {}", other.display_name()),
            (0, 0),
        )),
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
/// `b`, and return its result.
///
/// The CALLER supplies the input values, exactly as `hw_proof::Machine::step`
/// receives `a: &[D::V]`; the trait has no `input` method because `BvDomain` has
/// none.  `args` are in parameter order and must match the parameters' widths.
///
/// `file` is the document `checked` was made from.  (This is a divergence from the
/// sketch of VER04w 8.2, which passed only `checked`: `CheckedWarrantModule` does
/// not hold the model bodies, and they are the thing being lowered.)
pub fn lower<'a, B: Backend>(
    b: &mut B,
    file: &WarrantFile<'a>,
    checked: &CheckedWarrantModule,
    model: &str,
    args: &[B::V],
    limits: LowerLimits,
) -> Result<B::V, BlastError> {
    limits.validate()?;
    let decl = find_model(file, model).ok_or_else(|| BlastError::unknown_model(model))?;
    let sig = signature(checked, decl)?;
    if args.len() != sig.params.len() {
        return Err(BlastError::bad_arguments(
            model,
            format!("expected {} arguments, got {}", sig.params.len(), args.len()),
        ));
    }
    let mut env = HashMap::new();
    for (((name, ty), value), param) in sig.params.iter().zip(args).zip(&decl.params) {
        if b.width(value) != ty.width() {
            return Err(BlastError::bad_arguments(
                model,
                format!(
                    "argument `{name}` has width {}, the parameter has type {}",
                    b.width(value),
                    ty.name()
                ),
            ));
        }
        env.insert(param.name, Val { v: value.clone(), ty: *ty });
    }
    let mut lowerer = Lowerer {
        b,
        file,
        checked,
        limits,
        nodes: 0,
        depth: 0,
        stack: vec![model.to_string()],
    };
    let body = decl.body.as_ref().ok_or_else(|| BlastError::unknown_model(model))?;
    let out = lowerer.expr(body, &env)?;
    if out.ty != sig.result {
        return Err(BlastError::ill_typed(
            model,
            format!("the body has type {}, the model declares {}", out.ty.name(), sig.result.name()),
            (0, 0),
        ));
    }
    Ok(out.v)
}

/// The blastable signature of a model: parameter names and types, and the result.
pub(crate) struct Signature {
    pub(crate) params: Vec<(String, Ty)>,
    pub(crate) result: Ty,
}

/// Find the model `name` with a body (an alias like `model Nibble = Bits<4>` has none).
fn find_model<'f, 'a>(file: &'f WarrantFile<'a>, name: &str) -> Option<&'f ModelDecl<'a>> {
    file.declarations.iter().find_map(|d| match d {
        Declaration::Model(m) if m.name == name && m.body.is_some() => Some(m),
        _ => None,
    })
}

/// The signature of `decl` from the checker's types, or `W0812` naming the parameter
/// or the result that leaves the fragment.
pub(crate) fn signature(checked: &CheckedWarrantModule, decl: &ModelDecl<'_>) -> Result<Signature, BlastError> {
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
    let mut params = Vec::with_capacity(info.params.len());
    for (name, t) in &info.params {
        params.push((name.clone(), ty_of(model, &format!("parameter `{name}`"), t)?));
    }
    let result = ty_of(model, "the result", &info.target_type)?;
    Ok(Signature { params, result })
}

struct Lowerer<'x, 'a, B: Backend> {
    b: &'x mut B,
    file: &'x WarrantFile<'a>,
    checked: &'x CheckedWarrantModule,
    limits: LowerLimits,
    /// Expression nodes visited so far, inlined bodies included.
    nodes: u64,
    /// The one depth counter, across call boundaries.
    depth: u32,
    /// The models being lowered, innermost last (for diagnostics).
    stack: Vec<String>,
}

type Env<'a, V> = HashMap<&'a str, Val<V>>;

impl<'x, 'a, B: Backend> Lowerer<'x, 'a, B> {
    fn model(&self) -> &str {
        self.stack.last().map_or("", String::as_str)
    }

    fn not_blastable(&self, what: impl Into<String>, span: (usize, usize)) -> BlastError {
        BlastError::not_blastable(self.model(), what, span)
    }

    fn ill_typed(&self, what: impl Into<String>, span: (usize, usize)) -> BlastError {
        BlastError::ill_typed(self.model(), what, span)
    }

    /// Charge one node and one level of depth, before the node is lowered.
    fn enter(&mut self, span: (usize, usize)) -> Result<(), BlastError> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > self.limits.max_nodes {
            return Err(BlastError::budget(
                self.model(),
                BudgetKind::LoweringNodes,
                self.limits.max_nodes,
                span,
            ));
        }
        if self.depth >= self.limits.max_depth {
            return Err(BlastError::budget(
                self.model(),
                BudgetKind::LoweringDepth,
                u64::from(self.limits.max_depth),
                span,
            ));
        }
        self.depth += 1;
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Lower one expression node: charge it, lower it, then ask the backend whether
    /// its own (gate) budget is still intact.
    fn expr(&mut self, e: &'x Expression<'a>, env: &Env<'a, B::V>) -> Result<Val<B::V>, BlastError> {
        let span = span_of(e);
        self.enter(span)?;
        let result = self.expr_inner(e, env, span);
        self.leave();
        let value = result?;
        self.b.check_budget().map_err(|mut err| {
            if err.model.is_empty() {
                err.model = self.model().to_string();
            }
            if err.span == (0, 0) {
                err.span = span;
            }
            err
        })?;
        Ok(value)
    }

    fn expr_inner(
        &mut self,
        e: &'x Expression<'a>,
        env: &Env<'a, B::V>,
        span: (usize, usize),
    ) -> Result<Val<B::V>, BlastError> {
        match e {
            Expression::Grouped { inner, .. } => self.expr(inner, env),
            Expression::Literal { lit: Literal::Bool(v), .. } => Ok(Val {
                v: self.b.constant(1, u32::from(*v)),
                ty: Ty::Bool,
            }),
            Expression::Literal { .. } => Err(self.not_blastable(
                "an integer or byte literal outside a static position",
                span,
            )),
            Expression::Reference { name, widths, args, .. } => {
                self.reference(&name.segments, widths, args.as_deref(), env, span)
            }
            Expression::Unary { op: UnaryOp::Not, operand, .. } => {
                let a = self.expr(operand, env)?;
                self.need_bool(&a, "not", span)?;
                Ok(Val { v: self.b.not(&a.v), ty: Ty::Bool })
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
                self.need_bool(&c, "if", span)?;
                let t = self.expr(then_branch, env)?;
                let f = self.expr(else_branch, env)?;
                if t.ty != f.ty {
                    return Err(self.ill_typed(
                        format!("the arms of `if` have types {} and {}", t.ty.name(), f.ty.name()),
                        span,
                    ));
                }
                Ok(Val { v: self.b.mux(&c.v, &t.v, &f.v), ty: t.ty })
            }
            Expression::Match { .. } => Err(self.not_blastable("match", span)),
            Expression::Quantified { .. } => Err(self.not_blastable("a quantifier", span)),
            Expression::List { .. } => Err(self.not_blastable("a list literal", span)),
            Expression::Tuple { .. } => Err(self.not_blastable("a tuple", span)),
            Expression::Project { .. } => Err(self.not_blastable("a projection", span)),
        }
    }

    fn need_bool(&self, a: &Val<B::V>, what: &str, span: (usize, usize)) -> Result<(), BlastError> {
        if a.ty == Ty::Bool {
            Ok(())
        } else {
            Err(self.ill_typed(format!("`{what}` needs a Bool, found {}", a.ty.name()), span))
        }
    }

    /// Two operands of one `Bits` width, or an `IllTyped` error (the width check the
    /// checker did, repeated here so no backend assertion can fire).
    fn same_bits(
        &self,
        what: &str,
        l: &Val<B::V>,
        r: &Val<B::V>,
        span: (usize, usize),
    ) -> Result<u32, BlastError> {
        match (l.ty, r.ty) {
            (Ty::Bits(a), Ty::Bits(b)) if a == b => Ok(a),
            _ => Err(self.ill_typed(
                format!("`{what}` needs two Bits of one width, found {} and {}", l.ty.name(), r.ty.name()),
                span,
            )),
        }
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        l: Val<B::V>,
        r: Val<B::V>,
        span: (usize, usize),
    ) -> Result<Val<B::V>, BlastError> {
        let bool_of = |v: B::V| Val { v, ty: Ty::Bool };
        match op {
            BinaryOp::And | BinaryOp::Or | BinaryOp::Implies => {
                self.need_bool(&l, "and/or/=>", span)?;
                self.need_bool(&r, "and/or/=>", span)?;
                Ok(match op {
                    BinaryOp::And => bool_of(self.b.and(&l.v, &r.v)),
                    BinaryOp::Or => bool_of(self.b.or(&l.v, &r.v)),
                    _ => bool_of(self.b.implies(&l.v, &r.v)?),
                })
            }
            BinaryOp::Eq | BinaryOp::NotEq => {
                // `Bool == Bool` is XNOR, which is `eq` on 1-bit values.
                if l.ty != r.ty {
                    return Err(self.ill_typed(
                        format!("`==` needs one type, found {} and {}", l.ty.name(), r.ty.name()),
                        span,
                    ));
                }
                Ok(if op == BinaryOp::Eq {
                    bool_of(self.b.eq(&l.v, &r.v))
                } else {
                    bool_of(self.b.ne(&l.v, &r.v)?)
                })
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                self.same_bits("comparison", &l, &r, span)?;
                Ok(match op {
                    BinaryOp::Lt => bool_of(self.b.ult(&l.v, &r.v)),
                    BinaryOp::Le => bool_of(self.b.ule(&l.v, &r.v)?),
                    BinaryOp::Gt => bool_of(self.b.ugt(&l.v, &r.v)?),
                    _ => bool_of(self.b.uge(&l.v, &r.v)?),
                })
            }
            BinaryOp::Add | BinaryOp::Sub => {
                let n = self.same_bits("+/-", &l, &r, span)?;
                let v = if op == BinaryOp::Add {
                    self.b.add(&l.v, &r.v)
                } else {
                    self.b.sub(&l.v, &r.v)
                };
                Ok(Val { v, ty: Ty::Bits(n) })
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
    ) -> Result<Val<B::V>, BlastError> {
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
        if let Some(v) = self.builtin(name, widths, args, env, span)? {
            return Ok(v);
        }
        if find_model(self.file, name).is_some() {
            if !widths.is_empty() {
                return Err(self.ill_typed(format!("the model `{name}` takes no static argument"), span));
            }
            return self.call(name, args, env, span);
        }
        Err(self.not_blastable(format!("the call `{name}(..)`"), span))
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
    ) -> Result<Val<B::V>, BlastError> {
        let decl = find_model(self.file, name).ok_or_else(|| BlastError::unknown_model(name))?;
        let sig = signature(self.checked, decl)?;
        if args.len() != sig.params.len() {
            return Err(self.ill_typed(
                format!("`{name}` takes {} arguments, given {}", sig.params.len(), args.len()),
                span,
            ));
        }
        let mut callee_env: Env<'a, B::V> = HashMap::new();
        for ((arg, (pname, pty)), param) in args.iter().zip(&sig.params).zip(&decl.params) {
            let value = self.expr(arg, env)?;
            if value.ty != *pty {
                return Err(self.ill_typed(
                    format!("argument for `{pname}` of `{name}` has type {}, expected {}", value.ty.name(), pty.name()),
                    span,
                ));
            }
            callee_env.insert(param.name, value);
        }
        let body = decl.body.as_ref().ok_or_else(|| BlastError::unknown_model(name))?;
        self.stack.push(name.to_string());
        let out = self.expr(body, &callee_env);
        self.stack.pop();
        let out = out?;
        if out.ty != sig.result {
            return Err(self.ill_typed(
                format!("the body of `{name}` has type {}, it declares {}", out.ty.name(), sig.result.name()),
                span,
            ));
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
            other => Err(self.not_blastable(
                format!("{what} that is not an integer literal"),
                span_of(other),
            )),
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
            Err(self.ill_typed(
                format!("`{name}` takes {n} static arguments, given {}", widths.len()),
                span,
            ))
        }
    }

    fn bits_operand(&self, name: &str, a: &Val<B::V>, span: (usize, usize)) -> Result<u32, BlastError> {
        match a.ty {
            Ty::Bits(n) => Ok(n),
            Ty::Bool => Err(self.ill_typed(format!("`{name}` needs a Bits operand, found Bool"), span)),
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
    ) -> Result<Option<Val<B::V>>, BlastError> {
        let value = match name {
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
                Val { v: self.b.constant(n, k), ty: Ty::Bits(n) }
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
                Val { v: self.b.constant(n, k), ty: Ty::Bits(n) }
            }
            "to_nat" => return Err(self.not_blastable("`to_nat` (it yields a Nat)", span)),
            "extract" => {
                self.static_count(name, widths, 2, span)?;
                self.arity(name, args, 1, span)?;
                let hi = self.static_arg(widths, 0, 0, MAX_BITS_WIDTH - 1, "an `extract` bound", span)?;
                let lo = self.static_arg(widths, 1, 0, MAX_BITS_WIDTH - 1, "an `extract` bound", span)?;
                let a = self.expr(&args[0], env)?;
                let n = self.bits_operand(name, &a, span)?;
                if lo > hi || hi >= n {
                    return Err(self.ill_typed(format!("extract<{hi},{lo}> of Bits<{n}>"), span));
                }
                Val { v: self.b.extract(&a.v, hi, lo)?, ty: Ty::Bits(hi - lo + 1) }
            }
            // concat(a, b): a is the HIGH part (5.2 trap 3), passed straight through.
            "concat" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let hi = self.expr(&args[0], env)?;
                let lo = self.expr(&args[1], env)?;
                let (a, c) = (self.bits_operand(name, &hi, span)?, self.bits_operand(name, &lo, span)?);
                if a + c > MAX_BITS_WIDTH {
                    return Err(self.ill_typed(format!("concat to {} bits", a + c), span));
                }
                Val { v: self.b.concat(&hi.v, &lo.v), ty: Ty::Bits(a + c) }
            }
            // zext<M> / sext<M>: M is the TARGET width (5.2 trap 2).
            "zext" | "sext" => {
                self.static_count(name, widths, 1, span)?;
                self.arity(name, args, 1, span)?;
                let m = self.static_arg(widths, 0, 1, MAX_BITS_WIDTH, "a target width", span)?;
                let a = self.expr(&args[0], env)?;
                let n = self.bits_operand(name, &a, span)?;
                if m < n {
                    return Err(self.ill_typed(format!("{name}<{m}> narrows Bits<{n}>"), span));
                }
                let v = if name == "zext" {
                    self.b.zext(&a.v, m)?
                } else {
                    self.b.sext(&a.v, m)?
                };
                Val { v, ty: Ty::Bits(m) }
            }
            "bit_and" | "bit_or" | "bit_xor" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let l = self.expr(&args[0], env)?;
                let r = self.expr(&args[1], env)?;
                let n = self.same_bits(name, &l, &r, span)?;
                let v = match name {
                    "bit_and" => self.b.and(&l.v, &r.v),
                    "bit_or" => self.b.or(&l.v, &r.v),
                    _ => self.b.xor(&l.v, &r.v),
                };
                Val { v, ty: Ty::Bits(n) }
            }
            "bit_not" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 1, span)?;
                let a = self.expr(&args[0], env)?;
                let n = self.bits_operand(name, &a, span)?;
                Val { v: self.b.not(&a.v), ty: Ty::Bits(n) }
            }
            // shl / shr / sar (a, n): n is a literal; clamp it as a u64 FIRST (5.2 trap 1).
            "shl" | "shr" | "sar" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let a = self.expr(&args[0], env)?;
                let n = self.bits_operand(name, &a, span)?;
                let count = self.literal_u64(&args[1], "a shift count")?;
                let k = clamp_count(count, n);
                let v = match name {
                    "shl" => self.b.shl_const(&a.v, k)?,
                    "shr" => self.b.shr_const(&a.v, k)?,
                    _ => self.b.sar_const(&a.v, k)?,
                };
                Val { v, ty: Ty::Bits(n) }
            }
            "bit" => {
                self.static_count(name, widths, 0, span)?;
                self.arity(name, args, 2, span)?;
                let a = self.expr(&args[0], env)?;
                let n = self.bits_operand(name, &a, span)?;
                let index = self.literal_u64(&args[1], "a bit index")?;
                Val { v: self.b.bit(&a.v, clamp_count(index, n))?, ty: Ty::Bool }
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

/// The value of a constant integer expression: a literal, possibly negated or
/// parenthesised.
fn const_int(e: &Expression<'_>) -> Option<i128> {
    match strip_groups(e) {
        Expression::Literal { lit, .. } => match lit {
            Literal::Int(n) | Literal::U64(n) => Some(i128::from(*n)),
            Literal::U8(n) => Some(i128::from(*n)),
            Literal::Fixed(_, v) => Some(*v),
            Literal::Bool(_) | Literal::Bytes(_) => None,
        },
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

    #[test]
    fn ty_of_names_what_leaves_the_fragment() {
        assert_eq!(ty_of("m", "x", &Type::Bool).unwrap(), Ty::Bool);
        assert_eq!(ty_of("m", "x", &Type::Bits(16)).unwrap(), Ty::Bits(16));
        assert!(ty_of("m", "x", &Type::Bits(17)).unwrap_err().to_string().contains("17"));
        assert!(ty_of("m", "x", &Type::Bits(0)).is_err());
        let e = ty_of("m", "parameter `p`", &Type::Int).unwrap_err();
        assert!(e.to_string().contains("parameter `p` of type Int"), "{e}");
    }
}
