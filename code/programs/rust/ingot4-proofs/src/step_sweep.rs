//! # The mutation sweep of the Ingot-4 `step` model: `receipts/step-mutation.txt`
//!
//! `mutation.rs` asks, of every single-gate edit of the **netlist**, whether a claim notices.
//! This module asks the same of every edit of a fixed **catalogue** of single edits of the
//! **specification**: the Warrant ISA machine `isa_step` of
//! `code/specs/hardware/ingot4-isa.warrant` (VER04y section 13, slice 9). A specification edit
//! that nothing notices is a rule of the instruction set that no evidence constrains. The
//! catalogue is what is swept; it is not every possible specification fault.
//!
//! ## What an edit is
//!
//! One small change to the text of a model that `isa_step` reaches. The edits are a pure
//! function of the document, in document order ([`edits`]):
//!
//! | operator | change |
//! |---|---|
//! | `dual` | `==`/`!=`, `and`/`or`, `+`/`-` exchanged, both operands parenthesised |
//! | `negate`, `stuck-true`, `stuck-false` | the condition of an `if` |
//! | `operand-not`, `operand-true`, `operand-false` | each operand of an `and` or an `or` |
//! | `drop-not`, `bool` | a `not` removed, a Boolean literal flipped |
//! | `literal`, `index`, `window` | one bit of a constant, a `bit` index, an `extract` window |
//! | `swap-args` | two adjacent arguments of a call exchanged |
//! | `param`, `field` | a parameter or field replaced by every other one in scope of its type |
//! | `callee` | a call to a model replaced by a call to every other model of its signature |
//!
//! Three rules keep the catalogue honest. An exchange of the branches of an `if` is the same
//! function as negating its condition, so only `negate` is an edit. A `callee` replacement that
//! would make a model call itself is not a model, so it is not an edit. And nothing is skipped
//! in silence: a form the catalogue has no edit for is an **error**. That is a `match`, a list,
//! a quantifier, unary `-`, a projection, any binary operator the `dual` row does not name
//! (`<`, `>`, `<=`, `>=`, `*`, `=>`), a constant that is not a number, a `bits`, `bit` or
//! `extract` whose width or index is not a literal, and a constant wider than 64 bits.
//!
//! **Not covered.** The builtin operators are left as they are: `bit_xor` is never exchanged for
//! `bit_and` or `bit_or`, the width of `zext` is never moved, and `concat` is edited only by
//! exchanging its arguments (`swap-args`). The sweep says nothing about a fault of that kind.
//!
//! The `dual` edit is made on the tree, not on the text: `((a) or (b))` cannot re-associate
//! with its neighbours as a bare `or` in the middle of `x and y or z` would.
//!
//! ## How each edit is classified
//!
//! ```text
//!   edit --> parse and check -- refused with W0301 -------------------> ill-typed
//!              |               (any other refusal) ------------------> SURVIVOR
//!        miter: step(s, e) != step'(s, e)          (bit-blast both over the same variables)
//!              |-- UNSAT (DRAT checked), plain / under isa_inv(s) /
//!              |   and e is what `ext` produces ----- discharge the edited document IN FULL
//!              |        |-- accepted ------> equivalent: sat-equal / inv-equal / ext-equal
//!              |        |-- W0818 ---------> caught: claim  (the claim sees more than `step`)
//!              |        `-- any other code --> SURVIVOR
//!              |-- budget ran out ----------------------------------> SURVIVOR
//!              `-- SAT: a witness (s, e)
//!                      |-- the evaluator does not confirm it -------> SURVIVOR
//!                      |-- the edited claim fails at that point ----> caught: claim
//!                      `-- otherwise discharge the edited document IN FULL
//!                               |-- W0818 -------------------------> caught: claim
//!                               |-- `ok` or W0820: ask the CPU netlist, run from s
//!                               |        |-- it disagrees ---------> caught: netlist
//!                               |        |                (the line records `ok` or W0820)
//!                               |        `-- it agrees -----------> SURVIVOR
//!                               `-- any other code ---------------> SURVIVOR
//! ```
//!
//! A **survivor** is a failure of the sweep: an edit that is neither caught nor shown
//! equivalent. A budget that runs out is a survivor, never a catch.
//!
//! **The netlist is asked only after a verdict.** `ok` says the claim accepts the edit and
//! `W0820` says the claim is vacuous under it (a clock count no input selects): both are
//! answers about the edited document. Every other code, a budget (`W0813`, `W0819`), an engine
//! fault (`W0821`), a parse error or a code nobody knows, says that the discharge did not get as
//! far as an answer. Recording such a run as a netlist catch would let a broken or starved tool
//! count as evidence, so it is a survivor and the netlist is not consulted.
//!
//! ### Why the discharge is consulted for equivalent edits
//!
//! Equivalence is judged on `isa_step` alone, but shared models also feed `done1` and
//! `fetch_only`, which are part of the micro-architecture and of the claim. So an edit of
//! `two_byte` can leave `isa_step` unchanged as a function and still break the claim. Such an
//! edit is caught, not equivalent.
//!
//! ### Why the three certificates
//!
//! | certificate | equal on | why that is enough |
//! |---|---|---|
//! | `sat-equal` | every state and instruction | the same function |
//! | `inv-equal` | states with `sp != 3` | `isa_inv` is inductive: no run reaches `sp = 3` |
//! | `ext-equal` | also, `b2 = 0` unless `b1` starts a two-byte instruction | the second byte of a one-byte instruction does not exist; the claim's `ext 1` writes 0 |
//!
//! `two_byte` in the last assumption is the **original** document's, so an edit of `two_byte`
//! cannot widen its own excuse.
//!
//! ## Why there is a netlist refuter
//!
//! The claim of the document is that a clock-per-byte micro-architecture refines the ISA
//! machine. The two machines **share** model text (`hi`, `lo`, `carry_bit`, `add5`,
//! `jcn_any`, `two_byte`): an edit there changes both sides, and for some such edits the claim
//! still holds, as the full discharge shows. Those are refuted by the CPU **netlist**, which
//! shares no text with the document: the witness state is loaded into its flip-flops, it is
//! clocked through the instruction, and what it holds afterwards is compared with what the
//! edited model says. Before that comparison counts, the netlist must agree with the
//! **unedited** model at the same point; if it does not, the harness is wrong and the sweep
//! stops with an error.
//!
//! A netlist catch is therefore a comparison at **one point** on `hnl-aig`'s `step64`: rung
//! `tested`, not the Warrant engine. So is a claim catch at one point. A full-discharge
//! `W0818` is also reported as a concrete confirmed witness, so it carries `tested` too.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

use bit_blaster::aig::Edge;
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::Cnf;
use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::checker::{CheckedWarrantModule, FlatLeaf, Type};
use coding_adventures_warrant_grammar::codegen::EvalValue;
use coding_adventures_warrant_grammar::parser::{
    BinaryOp, Declaration, Expression, Literal, ModelDecl, QualifiedName, TypeExpr, UnaryOp,
    WarrantFile, Width,
};
use hnl_aig::CutAig;
use hw_proof::solve::{judge, solve_cnf, Judged};
use hw_proof::Limits;
use warrant_bitblast::{lower_flat, AigBackend, Backend, LowerLimits};
use warrant_machine::load::with_document;
use warrant_machine::prepare::with_prepared;
use warrant_machine::value::{encode, flat};
use warrant_machine::witness::Judge;
use warrant_machine::{discharge_document, DischargeLimits};

use crate::cpu_spec::{TopLayout, ORACLE_FROM_KIT};

/// The document whose `step` is edited.
pub const DOCUMENT: &str = include_str!("../../../../specs/hardware/ingot4-isa.warrant");
/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/step-mutation.txt";
/// The most edits a sweep will take; more is an error, not a silent cut.
pub const MAX_EDITS: usize = 8_192;
/// Solver conflicts per miter. Running out makes the edit a survivor.
pub const MAX_CONFLICTS: u64 = 10_000;
/// AND nodes of one miter (both copies of `step`). Over it, the edit is a survivor.
pub const MAX_ANDS: usize = 200_000;
/// Every this-many-th edit refuted at one point is also run through the full discharge engine.
pub const ENGINE_STRIDE: usize = 64;

const ISA: &str = "Ingot4Isa";
const CLAIM: &str = "step";
/// The one front-end code that means "not a model": a type error. Any other refusal of an
/// edited document is a survivor, so a parse error or a budget cannot pass for one.
const ILL_TYPED: &str = "W0301";
/// The discharge code of a refuted claim.
const REFUTED: &str = "W0818";
/// The discharge code of a vacuous claim: a verdict about the document, not a counterexample.
const VACUOUS: &str = "W0820";
/// What [`FullDischarge`] answers when the claim is accepted.
const ACCEPTED: &str = "ok";
/// The widest constant whose bits the `literal` edit can flip (it is held in a `u64`).
const MAX_LITERAL_BITS: u64 = 64;
/// The receipt's name of a catch the full discharge made.
const FULL_DISCHARGE: &str = "full-discharge";

/// The work one miter may use. The sweep runs under [`Budget::default`]; a test starves it to
/// see that an edit with no verdict is a survivor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Solver conflicts per solve.
    pub conflicts: u64,
    /// AND nodes of the two copies of `step`.
    pub ands: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            conflicts: MAX_CONFLICTS,
            ands: MAX_ANDS,
        }
    }
}

// -------------------------------------------------------------------- the edits --

/// One single edit of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// `<model>/<n>/<operator>`, stable for one document.
    pub id: String,
    /// The operator name.
    pub operator: &'static str,
    /// Byte ranges of the document and what replaces each, in order and not overlapping.
    pub replace: Vec<(usize, usize, String)>,
}

/// The document with `edit` made.
pub fn apply(source: &str, edit: &Edit) -> Result<String, String> {
    let mut out = String::new();
    let mut at = 0;
    for (lo, hi, text) in &edit.replace {
        let keep = source.get(at..*lo).ok_or("an edit range is not in order")?;
        out.push_str(keep);
        out.push_str(text);
        at = *hi;
    }
    out.push_str(source.get(at..).ok_or("an edit range is past the end")?);
    Ok(out)
}

fn span(e: &Expression<'_>) -> (usize, usize) {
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

/// The direct sub-expressions of the forms a hardware model body can hold.
fn children<'e, 'a>(e: &'e Expression<'a>) -> Vec<&'e Expression<'a>> {
    match e {
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => vec![condition, then_branch, else_branch],
        Expression::Binary { left, right, .. } => vec![left, right],
        Expression::Unary { operand, .. } => vec![operand],
        Expression::Grouped { inner, .. } => vec![inner],
        Expression::Project { base, .. } => vec![base],
        Expression::Reference { args, .. } => args.iter().flatten().collect(),
        Expression::Tuple { elements, .. } => elements.iter().collect(),
        _ => Vec::new(),
    }
}

/// The record fields of the document: record name to `(field, type)`.
type Records = BTreeMap<String, Vec<(String, Type)>>;

/// A model the `callee` edit can name: its parameter types and its result type.
struct Signature {
    name: String,
    params: Vec<Type>,
    result: Type,
    /// The models it calls, directly or not, itself included.
    reaches: BTreeSet<String>,
}

struct Catalogue<'s> {
    source: &'s str,
    records: Records,
    /// Every model of the document, in declaration order.
    signatures: Vec<Signature>,
    /// Everything of the model being walked that a reference can name, with its type: each
    /// parameter, and each field of a record parameter.
    atoms: Vec<(String, Type)>,
    model: String,
    n: usize,
    out: Vec<Edit>,
}

impl Catalogue<'_> {
    fn text(&self, s: (usize, usize)) -> Result<String, String> {
        let t = self.source.get(s.0..s.1);
        t.map(str::to_string)
            .ok_or_else(|| format!("a span of `{}` is not in the document", self.model))
    }

    fn push(&mut self, operator: &'static str, replace: Vec<(usize, usize, String)>) {
        let id = format!("{}/{}/{operator}", self.model, self.n);
        self.n += 1;
        self.out.push(Edit {
            id,
            operator,
            replace,
        });
    }

    fn one(&mut self, operator: &'static str, s: (usize, usize), text: impl Into<String>) {
        self.push(operator, vec![(s.0, s.1, text.into())]);
    }

    /// Replace the text of one expression by another's and back.
    fn exchange(
        &mut self,
        operator: &'static str,
        a: (usize, usize),
        b: (usize, usize),
    ) -> Result<(), String> {
        let (ta, tb) = (self.text(a)?, self.text(b)?);
        if ta != tb {
            self.push(operator, vec![(a.0, a.1, tb), (b.0, b.1, ta)]);
        }
        Ok(())
    }

    /// The dual operator, written over the two operands **as trees**: both are parenthesised,
    /// and so is the whole, so no neighbouring operator can take an operand away.
    fn binary(
        &mut self,
        op: BinaryOp,
        left: &Expression<'_>,
        right: &Expression<'_>,
        whole: (usize, usize),
    ) -> Result<(), String> {
        let to = match op {
            BinaryOp::Eq => "!=",
            BinaryOp::NotEq => "==",
            BinaryOp::And => "or",
            BinaryOp::Or => "and",
            BinaryOp::Add => "-",
            BinaryOp::Sub => "+",
            // No other operator has a dual here. One that turned up would be a rule of the
            // instruction set with no edit, so the sweep stops and says so.
            other => {
                return Err(format!(
                    "`{}` uses `{other:?}`, which the catalogue does not edit",
                    self.model
                ));
            }
        };
        let (l, r) = (self.text(span(left))?, self.text(span(right))?);
        self.one("dual", whole, format!("(({l}) {to} ({r}))"));
        Ok(())
    }

    /// Each operand of `and` / `or` negated, stuck true and stuck false.
    fn operands(&mut self, operand: &Expression<'_>) -> Result<(), String> {
        let at = span(operand);
        let text = self.text(at)?;
        self.one("operand-not", at, format!("(not ({text}))"));
        for (operator, value) in [("operand-true", "true"), ("operand-false", "false")] {
            if text != value {
                self.one(operator, at, value);
            }
        }
        Ok(())
    }

    /// A reference to a parameter or a field, replaced by each other one of the same type.
    fn replaced(&mut self, segments: &[&str], s: (usize, usize)) {
        let name = segments.join(".");
        let Some(ty) = self
            .atoms
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| t.clone())
        else {
            return;
        };
        let operator = if segments.len() == 1 {
            "param"
        } else {
            "field"
        };
        let others: Vec<String> = self
            .atoms
            .iter()
            .filter(|(n, t)| *n != name && *t == ty)
            .map(|(n, _)| n.clone())
            .collect();
        for other in others {
            self.one(operator, s, other);
        }
    }

    /// A call to a model, made a call to each other model of the same signature. One that
    /// would reach back to the model being edited is recursion, which is not a model.
    fn callee(&mut self, name: &QualifiedName<'_>) -> Result<(), String> {
        let [called] = name.segments.as_slice() else {
            return Ok(());
        };
        let Some(sig) = self.signatures.iter().find(|s| s.name == *called) else {
            return Ok(());
        };
        let others: Vec<String> = self
            .signatures
            .iter()
            .filter(|o| o.name != sig.name && o.params == sig.params && o.result == sig.result)
            .filter(|o| !o.reaches.contains(&self.model))
            .map(|o| o.name.clone())
            .collect();
        if others.is_empty() {
            return Ok(());
        }
        if self.text(name.span)? != *called {
            return Err(format!(
                "the name of a call in `{}` has no span",
                self.model
            ));
        }
        for other in others {
            self.one("callee", name.span, other);
        }
        Ok(())
    }

    fn reference(
        &mut self,
        name: &QualifiedName<'_>,
        widths: &[Width<'_>],
        args: Option<&[Expression<'_>]>,
        s: (usize, usize),
    ) -> Result<(), String> {
        let segments = name.segments.as_slice();
        let called = segments.join(".");
        let number = |e: &Expression<'_>| match e {
            Expression::Literal {
                lit: Literal::U64(v) | Literal::Int(v),
                ..
            } => Some(*v),
            Expression::Literal {
                lit: Literal::U8(v),
                ..
            } => Some(u64::from(*v)),
            _ => None,
        };
        match (called.as_str(), widths, args.unwrap_or(&[])) {
            // `bits<W>(n)`: each bit of the constant flipped on its own, every one of the `W`.
            ("bits", [Width::Literal(w)], [a]) if *w <= MAX_LITERAL_BITS => {
                let v = number(a).ok_or_else(|| self.uneditable("bits"))?;
                for k in 0..*w {
                    self.one("literal", span(a), (v ^ (1u64 << k)).to_string());
                }
            }
            // `bit(x, k)`: the index moved by one each way (the checker refuses a bad one).
            ("bit", [], [_, k]) => {
                let v = number(k).ok_or_else(|| self.uneditable("bit"))?;
                if v > 0 {
                    self.one("index", span(k), (v - 1).to_string());
                }
                self.one("index", span(k), (v + 1).to_string());
            }
            // `extract<h,l>(x)`: the window moved by one each way.
            ("extract", [Width::Literal(h), Width::Literal(l)], _) => {
                let text = self.text(s)?;
                let close = text.find('>').ok_or("`extract` without `>`")?;
                let head = (s.0, s.0 + close + 1);
                if *l > 0 {
                    let t = format!("extract<{},{}>", h - 1, l - 1);
                    self.one("window", head, t);
                }
                self.one("window", head, format!("extract<{},{}>", h + 1, l + 1));
            }
            // The same three builtins in any other shape would be left unedited.
            ("bits" | "bit" | "extract", _, _) => return Err(self.uneditable(&called)),
            (_, _, list) => {
                if args.is_none() {
                    self.replaced(segments, s);
                } else {
                    self.callee(name)?;
                    for pair in list.windows(2) {
                        self.exchange("swap-args", span(&pair[0]), span(&pair[1]))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The error for a builtin written in a form that has no edit.
    fn uneditable(&self, builtin: &str) -> String {
        format!(
            "`{}` writes `{builtin}` in a form the catalogue does not edit",
            self.model
        )
    }

    fn walk(&mut self, e: &Expression<'_>) -> Result<(), String> {
        match e {
            Expression::Conditional { condition, .. } => {
                let c = span(condition);
                let text = self.text(c)?;
                self.one("negate", c, format!("not ({text})"));
                self.one("stuck-true", c, "true");
                self.one("stuck-false", c, "false");
            }
            Expression::Binary {
                op,
                left,
                right,
                span: s,
            } => {
                self.binary(*op, left, right, *s)?;
                if matches!(op, BinaryOp::And | BinaryOp::Or) {
                    self.operands(left)?;
                    self.operands(right)?;
                }
            }
            Expression::Unary {
                op: UnaryOp::Not,
                operand,
                span: s,
            } => {
                let text = self.text(span(operand))?;
                self.one("drop-not", *s, format!("({text})"));
            }
            Expression::Literal {
                lit: Literal::Bool(b),
                span: s,
            } => self.one("bool", *s, (!b).to_string()),
            Expression::Reference {
                name,
                widths,
                args,
                span: s,
            } => {
                self.reference(name, widths, args.as_deref(), *s)?;
                // The literal of `bits<W>(n)` is handled above.
                if matches!(name.segments.as_slice(), ["bits"]) {
                    return Ok(());
                }
            }
            // The catalogue has no edit of these: refusing is better than skipping them.
            Expression::Match { .. } | Expression::List { .. } | Expression::Quantified { .. } => {
                return Err(format!(
                    "`{}` has a `match`, a list or a quantifier, which the catalogue does not edit",
                    self.model
                ));
            }
            Expression::Unary {
                op: UnaryOp::Neg, ..
            }
            | Expression::Project { .. } => {
                return Err(format!(
                    "`{}` has a unary `-` or a projection, which the catalogue does not edit",
                    self.model
                ));
            }
            // A number is edited by the `bits`, `bit` or `extract` that holds it.
            Expression::Literal {
                lit: Literal::U64(_) | Literal::U8(_) | Literal::Int(_),
                ..
            } => {}
            Expression::Literal { .. } => {
                return Err(format!(
                    "`{}` has a constant the catalogue does not edit",
                    self.model
                ));
            }
            // No edit of the bracket itself: its contents are walked below.
            Expression::Grouped { .. } | Expression::Tuple { .. } => {}
        }
        for child in children(e) {
            self.walk(child)?;
        }
        Ok(())
    }
}

fn model_map<'f, 'a>(file: &'f WarrantFile<'a>) -> BTreeMap<&'a str, &'f ModelDecl<'a>> {
    file.declarations
        .iter()
        .filter_map(|d| match d {
            Declaration::Model(m) => Some((m.name, m)),
            _ => None,
        })
        .collect()
}

/// The type a record field is declared with, resolved through the document's type aliases.
fn field_type(t: &TypeExpr<'_>, aliases: &BTreeMap<String, Type>) -> Result<Type, String> {
    Ok(match t {
        TypeExpr::Bits { width, .. } => Type::Bits(*width),
        TypeExpr::Named { name: "Bool", .. } => Type::Bool,
        TypeExpr::Named { name, .. } => aliases
            .get(*name)
            .cloned()
            .unwrap_or_else(|| Type::Adt((*name).to_string())),
        other => return Err(format!("a record field of an unexpected type: {other:?}")),
    })
}

/// The models `root` calls, directly or not, itself included.
fn reach(root: &str, models: &BTreeMap<&str, &ModelDecl<'_>>) -> BTreeSet<String> {
    let names: HashSet<&str> = models.keys().copied().collect();
    let mut reached = BTreeSet::new();
    let mut todo = vec![root.to_string()];
    while let Some(n) = todo.pop() {
        if !reached.insert(n.clone()) {
            continue;
        }
        if let Some(body) = models.get(n.as_str()).and_then(|m| m.body.as_ref()) {
            let mut out = BTreeSet::new();
            body.mentioned_names(&names, &mut out);
            todo.extend(out);
        }
    }
    reached
}

/// Every edit of the models `root` reaches, in document order.
pub fn edits(source: &str, root: &str) -> Result<Vec<Edit>, String> {
    let found = with_document(source.as_bytes(), |file, checked| {
        let models = model_map(file);
        if !models.contains_key(root) {
            return Err(format!("the document has no model `{root}`"));
        }
        let reached = reach(root, &models);
        let mut records = Records::new();
        for d in &file.declarations {
            if let Declaration::Record(r) = d {
                let fields = r.fields.iter().map(|f| {
                    let ty = field_type(&f.ty, &checked.type_aliases)?;
                    Ok::<_, String>((f.name.to_string(), ty))
                });
                records.insert(r.name.to_string(), fields.collect::<Result<_, _>>()?);
            }
        }
        let signatures = file
            .declarations
            .iter()
            .filter_map(|d| match d {
                Declaration::Model(m) => checked.models.get(m.name),
                _ => None,
            })
            .map(|m| Signature {
                name: m.name.clone(),
                params: m.params.iter().map(|(_, t)| t.clone()).collect(),
                result: m.target_type.clone(),
                reaches: reach(&m.name, &models),
            })
            .collect();
        let mut c = Catalogue {
            source,
            records,
            signatures,
            atoms: Vec::new(),
            model: String::new(),
            n: 0,
            out: Vec::new(),
        };
        // Document order, so the ids and the receipt do not depend on a map.
        for d in &file.declarations {
            let Declaration::Model(m) = d else { continue };
            let Some(body) = m.body.as_ref().filter(|_| reached.contains(m.name)) else {
                continue;
            };
            c.model = m.name.to_string();
            c.n = 0;
            c.atoms = Vec::new();
            let params = checked.models.get(m.name).map(|m| m.params.as_slice());
            for (name, ty) in params.unwrap_or(&[]) {
                c.atoms.push((name.clone(), ty.clone()));
                if let Type::Adt(record) = ty {
                    for (field, ty) in c.records.get(record).into_iter().flatten() {
                        c.atoms.push((format!("{name}.{field}"), ty.clone()));
                    }
                }
            }
            c.walk(body)?;
            if c.out.len() > MAX_EDITS {
                return Err(format!("more than {MAX_EDITS} edits"));
            }
        }
        Ok(c.out)
    });
    found.map_err(|d| d.to_string())?
}

// -------------------------------------------------------------- the equivalence --

/// A point at which the edited step differs from the original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    /// The ISA state, leaf by leaf, least significant bit first.
    pub state: Vec<bool>,
    /// The first instruction byte.
    pub b1: u8,
    /// The second.
    pub b2: u8,
    /// The `TEST` pin.
    pub test: bool,
    /// The next state by the unedited model (the evaluator's).
    pub original: Vec<bool>,
    /// The next state by the edited model (the evaluator's).
    pub edited: Vec<bool>,
}

/// What an UNSAT miter showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Certificate {
    /// Equal on every state and input.
    SatEqual,
    /// Equal where `isa_inv` holds.
    InvEqual,
    /// Equal where `isa_inv` holds and the second byte is one `ext` can produce.
    ExtEqual,
}

impl Certificate {
    /// The receipt's word.
    pub fn form(self) -> &'static str {
        match self {
            Certificate::SatEqual => "sat-equal",
            Certificate::InvEqual => "inv-equal",
            Certificate::ExtEqual => "ext-equal",
        }
    }
}

enum Miter {
    Equal(Certificate),
    Differs(Vec<bool>),
    NoVerdict(String),
}

fn widths(layout: &[FlatLeaf]) -> impl Iterator<Item = u32> + '_ {
    layout.iter().map(|l| l.width)
}

/// Compare `isa_step` of the two documents over shared variables.
fn miter(
    original: (&WarrantFile<'_>, &CheckedWarrantModule),
    edited: (&WarrantFile<'_>, &CheckedWarrantModule),
    budget: Budget,
) -> Result<Miter, String> {
    let limits = Limits {
        max_conflicts: budget.conflicts,
        ..Limits::ROUTE
    };
    let fail = |e: warrant_bitblast::BlastError| e.to_string();
    let m = original
        .1
        .machines
        .get(ISA)
        .ok_or("the document has no ISA machine")?;
    let mut b = AigBackend::new(budget.ands as u64);
    let state: Vec<BitVec> = widths(&m.state_layout).map(|w| b.input(w)).collect();
    let input: Vec<BitVec> = widths(&m.input_layout).map(|w| b.input(w)).collect();
    let args: Vec<BitVec> = state.iter().chain(&input).cloned().collect();
    let lower = LowerLimits::default();
    let run = |b: &mut AigBackend, d: (&WarrantFile<'_>, &CheckedWarrantModule), model, a| {
        lower_flat(b, d.0, d.1, model, a, lower)
    };
    let before = run(&mut b, original, "isa_step", &args).map_err(fail)?;
    let after = match run(&mut b, edited, "isa_step", &args) {
        Ok(v) => v,
        Err(e) => return Ok(Miter::NoVerdict(e.to_string())),
    };
    let mut differ = b.constant(1, 0);
    for (x, y) in before.iter().zip(&after) {
        let d = b.xor(x, y);
        for k in 0..b.width(&d) {
            let one = b.slice(&d, k, k);
            differ = b.or(&differ, &one);
        }
    }
    let inv = run(&mut b, original, "isa_inv", &state).map_err(fail)?;
    let two = run(&mut b, original, "two_byte", &input[..1]).map_err(fail)?;
    let zero = b.constant(8, 0);
    let b2_zero = b.eq(&input[1], &zero);
    let produced = b.or(&two[0], &b2_zero);
    let edge = |v: &BitVec| v.bits.first().copied().unwrap_or(Edge::FALSE);
    let (differ, inv, produced) = (edge(&differ), edge(&inv[0]), edge(&produced));
    let aig = b.into_aig();
    let n = aig.num_inputs();
    let tries: [(Certificate, &[Edge]); 3] = [
        (Certificate::SatEqual, &[differ]),
        (Certificate::InvEqual, &[differ, inv]),
        (Certificate::ExtEqual, &[differ, inv, produced]),
    ];
    let mut model = Vec::new();
    for (certificate, asserted) in tries {
        let mut cnf = Cnf::new(0);
        let mut t = Tseitin::new();
        for &e in asserted {
            t.assert_true(&aig, e, &mut cnf);
        }
        let out = solve_cnf(&cnf, limits.max_conflicts, true);
        match judge(&cnf, &out, &limits) {
            Ok(Judged::Holds(_)) => return Ok(Miter::Equal(certificate)),
            Ok(Judged::Model(m)) => {
                model = (0..n)
                    .map(|k| t.input_value(&aig, k, &m).unwrap_or(false))
                    .collect();
            }
            Err(e) => return Ok(Miter::NoVerdict(e.to_string())),
        }
    }
    Ok(Miter::Differs(model))
}

// ------------------------------------------------------------------ the refuters --

/// An engine that may refute an edited document at a witness. Refuters are injected, so a
/// test can show what survives without one.
pub trait Refuter {
    /// The name the receipt gives it.
    fn name(&self) -> &'static str;
    /// `Ok(true)`: the edited model is refuted at `w`. `Err`: the harness itself is wrong.
    fn refutes(
        &self,
        file: &WarrantFile<'_>,
        checked: &CheckedWarrantModule,
        w: &Witness,
    ) -> Result<bool, String>;
}

/// The edited document's own refinement claim, run at one point by the evaluator.
pub struct ClaimRefuter;

/// The uarch leaf that holds the ISA leaf, or `None` for a control leaf (which is 0).
fn isa_name(uarch: &str) -> Option<&str> {
    match uarch {
        // `uarch_abs`: ISA slot k is netlist slot (k + 1) mod 3.
        "e0" => Some("stack2"),
        "e1" => Some("stack0"),
        "e2" => Some("stack1"),
        "phase" | "ir" => None,
        other => Some(other),
    }
}

fn leaf<'b>(layout: &[FlatLeaf], bits: &'b [bool], path: &str) -> Result<&'b [bool], String> {
    layout
        .iter()
        .find(|l| l.path == path)
        .and_then(|l| bits.get(l.offset as usize..(l.offset + l.width) as usize))
        .ok_or_else(|| format!("no leaf `{path}`"))
}

fn bits_of(v: u64, n: usize) -> Vec<bool> {
    (0..n).map(|k| (v >> k) & 1 == 1).collect()
}

fn number(bits: &[bool]) -> u64 {
    bits.iter().rev().fold(0, |a, &b| (a << 1) | u64::from(b))
}

fn value(
    records: &warrant_machine::value::Records,
    ty: &coding_adventures_warrant_grammar::checker::Type,
    bits: &[bool],
) -> Result<EvalValue, String> {
    let mut rest = bits;
    encode(records, ty, &mut rest)
        .filter(|_| rest.is_empty())
        .ok_or_else(|| "a value of the wrong shape".to_string())
}

impl Refuter for ClaimRefuter {
    fn name(&self) -> &'static str {
        "claim"
    }

    fn refutes(
        &self,
        file: &WarrantFile<'_>,
        checked: &CheckedWarrantModule,
        w: &Witness,
    ) -> Result<bool, String> {
        let limits = DischargeLimits::default();
        let run = with_prepared(file, checked, CLAIM, &limits, |p| {
            let judge = Judge::new(p);
            let (isa, uarch) = (p.spec_m, p.impl_m);
            let answer = || -> Result<bool, String> {
                let mut u = Vec::new();
                for l in &uarch.state_layout {
                    match isa_name(&l.path) {
                        Some(n) => u.extend(leaf(&isa.state_layout, &w.state, n)?),
                        None => u.extend(bits_of(0, l.width as usize)),
                    }
                }
                let u = value(&uarch.records, &uarch.state, &u)?;
                let clock = |rom: u8| {
                    let mut bits = bits_of(u64::from(rom), 8);
                    bits.push(w.test);
                    value(&uarch.records, &uarch.inputs, &bits)
                };
                let (i1, i2) = (clock(w.b1)?, clock(w.b2)?);
                let call = |name: &str, args: &[EvalValue]| {
                    judge.call(name, args).map_err(|e| e.to_string())
                };
                let a = call("uarch_abs", std::slice::from_ref(&u))?;
                if flat(&a).as_deref() != Some(&w.state[..]) {
                    return Err("the witness state does not map to itself".to_string());
                }
                let one = call("done1", &[a.clone(), i1.clone()])? == EvalValue::Bool(true);
                let inputs = if one {
                    vec![i1.clone()]
                } else {
                    vec![i1.clone(), i2]
                };
                let after = judge.states(&u, &inputs).map_err(|e| e.to_string())?;
                let last = after.last().ok_or("no clock ran")?;
                let image = call("uarch_abs", std::slice::from_ref(last))?;
                let ext = if one { "ext1" } else { "ext2" };
                let e = call(ext, &inputs)?;
                Ok(call("isa_step", &[a, e])? != image)
            };
            Ok(answer())
        });
        run.map_err(|d| d.to_string())?
    }
}

/// The CPU netlist at `W = 12`, clocked from the witness state.
pub struct NetlistRefuter<'c> {
    /// The netlist, its flops cut.
    pub cut: &'c CutAig,
    /// Where the flops are.
    pub layout: &'c TopLayout,
}

impl NetlistRefuter<'_> {
    /// The flops of each ISA leaf, by the leaf's name.
    fn flops(&self, name: &str) -> Result<Vec<usize>, String> {
        let l = self.layout;
        let reg = name.strip_prefix('r').and_then(|n| n.parse::<usize>().ok());
        let slot = name
            .strip_prefix("stack")
            .and_then(|n| n.parse::<usize>().ok());
        Ok(match name {
            "pc" => l.pc.clone(),
            "acc" => l.acc.clone(),
            "cy" => vec![l.cy],
            "sp" => l.ptr.to_vec(),
            "halted" => vec![l.halted],
            _ => match (reg, slot) {
                (Some(r), _) => l.regs.get(r).cloned().ok_or("no such register")?,
                (_, Some(k)) => {
                    let from = ORACLE_FROM_KIT.get(k).ok_or("no such stack slot")?;
                    l.entries[*from].clone()
                }
                _ => return Err(format!("no flop for `{name}`")),
            },
        })
    }

    /// The ISA state the netlist holds after the instruction, started from `w`.
    fn run(&self, layout: &[FlatLeaf], w: &Witness) -> Result<Vec<bool>, String> {
        let mut state = vec![0u64; self.cut.s.len()];
        for l in layout {
            let bits = leaf(layout, &w.state, &l.path)?;
            for (flop, &bit) in self.flops(&l.path)?.into_iter().zip(bits) {
                *state.get_mut(flop).ok_or("a flop out of range")? = u64::from(bit);
            }
        }
        for byte in [w.b1, w.b2] {
            let mut inputs = Vec::new();
            for port in &self.cut.input_ports {
                let v = match port.name.as_str() {
                    "rom_data" => u64::from(byte),
                    "test" => u64::from(w.test),
                    // `rst`: held low.
                    _ => 0,
                };
                // The clock bit is not an input of the transition.
                let bits = (0..port.bits.bits.len()).filter(|&i| Some(i) != port.clock_bit);
                inputs.extend(bits.map(|i| (v >> i) & 1));
            }
            let next = self
                .cut
                .step64(&inputs, &state)
                .map_err(|e| e.to_string())?;
            state = next.d.iter().map(|x| x & 1).collect();
            if state.get(self.layout.phase) == Some(&0) {
                break;
            }
        }
        let mut out = Vec::new();
        for l in layout {
            for flop in self.flops(&l.path)? {
                out.push(state.get(flop).ok_or("a flop out of range")? & 1 == 1);
            }
        }
        Ok(out)
    }
}

impl Refuter for NetlistRefuter<'_> {
    fn name(&self) -> &'static str {
        "netlist"
    }

    fn refutes(
        &self,
        _: &WarrantFile<'_>,
        checked: &CheckedWarrantModule,
        w: &Witness,
    ) -> Result<bool, String> {
        let m = checked.machines.get(ISA).ok_or("no ISA machine")?;
        let got = self.run(&m.state_layout, w)?;
        if got != w.original {
            return Err(format!(
                "the netlist disagrees with the UNEDITED model at b1={:#04x}: the harness is wrong",
                w.b1
            ));
        }
        Ok(got != w.edited)
    }
}

// ------------------------------------------------------------------ the discharge --

/// The claim in full: every obligation of the edited document, solved and checked. It is
/// injected, so a test can reach the outcomes a sound engine never gives.
pub trait Discharge {
    /// `"ok"` when the claim is accepted, else the diagnostic code.
    fn code(&self, document: &str) -> String;
}

/// [`discharge_document`] with its default budgets.
pub struct FullDischarge;

impl Discharge for FullDischarge {
    fn code(&self, document: &str) -> String {
        match discharge_document(document.as_bytes(), CLAIM, &DischargeLimits::default()) {
            Ok(_) => ACCEPTED.to_string(),
            Err(d) => d.code,
        }
    }
}

/// What may refute an edit, in the order the flow of the module header asks them.
pub struct Engines<'e> {
    /// The claim run at the one witness point.
    pub replay: &'e [&'e dyn Refuter],
    /// The claim in full.
    pub discharge: &'e dyn Discharge,
    /// The CPU netlist at the witness point, asked only when no claim refutation was found.
    pub netlist: &'e [&'e dyn Refuter],
}

// --------------------------------------------------------------------- the sweep --

/// What became of one edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The checker refuses the edited document: not a model, so not an edit of the model.
    IllTyped(String),
    /// Equivalent, with a DRAT-checked certificate.
    Equivalent(Certificate),
    /// Refuted at a confirmed witness: `claim` (the claim run at the one point),
    /// `full-discharge` (the claim solved in full), or the name of a replay refuter.
    Caught(&'static str),
    /// Refuted at one point by the CPU netlist, and by no claim refutation; holds what the
    /// full discharge of the edited document said: `ok` (the claim accepts the edit) or
    /// `W0820` (the claim is vacuous under it). No other code reaches the netlist.
    Netlist(String),
    /// Neither caught nor shown equivalent: a failure.
    Survivor(String),
}

/// One edit and its outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditResult {
    /// The edit.
    pub id: String,
    /// What became of it.
    pub outcome: Outcome,
}

/// The unedited document's values at a witness point.
fn step_of(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    w: &Witness,
) -> Result<Vec<bool>, String> {
    let limits = DischargeLimits::default();
    let run = with_prepared(file, checked, CLAIM, &limits, |p| {
        let judge = Judge::new(p);
        let m = p.spec_m;
        let answer = || -> Result<Vec<bool>, String> {
            let s = value(&m.records, &m.state, &w.state)?;
            let mut bits = bits_of(u64::from(w.b1), 8);
            bits.extend(bits_of(u64::from(w.b2), 8));
            bits.push(w.test);
            let e = value(&m.records, &m.inputs, &bits)?;
            let next = judge.call("isa_step", &[s, e]).map_err(|e| e.to_string())?;
            flat(&next).ok_or_else(|| "a step that is not bits".to_string())
        };
        Ok(answer())
    });
    run.map_err(|d| d.to_string())?
}

/// The witness in a solver model: state bits, then `b1`, `b2`, `test`.
fn witness_of(model: &[bool]) -> Result<Witness, String> {
    let n = model.len().checked_sub(17).ok_or("a short model")?;
    let (state, input) = model.split_at(n);
    Ok(Witness {
        state: state.to_vec(),
        b1: number(&input[..8]) as u8,
        b2: number(&input[8..16]) as u8,
        test: input[16],
        original: Vec::new(),
        edited: Vec::new(),
    })
}

/// An edit the miter shows equivalent is still an edit of the document: the claim has models
/// (`done1`, `fetch_only`) that the miter of `isa_step` does not see.
fn equivalent(certificate: Certificate, discharge: &str) -> Outcome {
    match discharge {
        ACCEPTED => Outcome::Equivalent(certificate),
        REFUTED => Outcome::Caught(FULL_DISCHARGE),
        code => Outcome::Survivor(format!(
            "{} by the miter, and the discharge gives {code}",
            certificate.form()
        )),
    }
}

/// Classify an edit whose miter found the two `step`s different at `w`.
///
/// `edited` is the parsed and checked edited document and `text` its source (the discharge
/// takes bytes). `w.original` and `w.edited` are the **evaluator's** next states of the two
/// documents at the solver's point; this is where they are held against each other, so a
/// solver model the evaluator does not bear out is never handed to a refuter.
pub fn judge_witness(
    edited: (&WarrantFile<'_>, &CheckedWarrantModule),
    text: &str,
    w: &Witness,
    engines: &Engines<'_>,
) -> Result<Outcome, String> {
    let (file, checked) = edited;
    if w.original == w.edited {
        return Ok(Outcome::Survivor(
            "the evaluator does not confirm the solver's witness".to_string(),
        ));
    }
    for r in engines.replay {
        if r.refutes(file, checked, w)? {
            return Ok(Outcome::Caught(r.name()));
        }
    }
    let code = engines.discharge.code(text);
    let at = format!("differs at b1={:#04x} b2={:#04x}", w.b1, w.b2);
    match code.as_str() {
        REFUTED => return Ok(Outcome::Caught(FULL_DISCHARGE)),
        // A verdict about the document: the netlist may now be asked.
        ACCEPTED | VACUOUS => {}
        // A budget, a fault or an unknown code is no verdict, and no netlist run turns it
        // into one.
        other => {
            return Ok(Outcome::Survivor(format!(
                "{at}, the discharge gives {other}, which is no verdict"
            )));
        }
    }
    for r in engines.netlist {
        if r.refutes(file, checked, w)? {
            return Ok(Outcome::Netlist(code));
        }
    }
    Ok(Outcome::Survivor(format!(
        "{at}, the discharge gives {code} and nothing refutes it"
    )))
}

/// Classify one edit of `source`.
pub fn judge_edit(
    source: &str,
    edit: &Edit,
    engines: &Engines<'_>,
    budget: Budget,
) -> Result<Outcome, String> {
    let text = apply(source, edit)?;
    let run = with_document(source.as_bytes(), |file, checked| {
        let inner = with_document(text.as_bytes(), |edited, echecked| {
            let found = match miter((file, checked), (edited, echecked), budget)? {
                Miter::Equal(c) => return Ok(equivalent(c, &engines.discharge.code(&text))),
                Miter::NoVerdict(why) => return Ok(Outcome::Survivor(why)),
                Miter::Differs(model) => model,
            };
            let mut w = witness_of(&found)?;
            w.original = step_of(file, checked, &w)?;
            w.edited = step_of(edited, echecked, &w)?;
            judge_witness((edited, echecked), &text, &w, engines)
        });
        match inner {
            Ok(r) => r,
            // The parser or the checker refused the edited text.
            Err(d) if d.code == ILL_TYPED => Ok(Outcome::IllTyped(d.code)),
            Err(d) => Ok(Outcome::Survivor(format!(
                "the front end refuses with {}",
                d.code
            ))),
        }
    });
    run.map_err(|d| d.to_string())?
}

/// The whole sweep.
#[derive(Clone, Debug)]
pub struct Report {
    /// The SHA-256 of the document.
    pub document: String,
    /// `module <top> netlist hnlf-sha256:<hex>` of the netlist the netlist refuter ran.
    pub netlist: String,
    /// One per edit, in catalogue order.
    pub results: Vec<EditResult>,
    /// `(edit, code)` for each sampled edit refuted at one point, run through the discharge.
    pub engine: Vec<(String, String)>,
}

impl Report {
    /// How many outcomes satisfy `f`.
    pub fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.results.iter().filter(|r| f(&r.outcome)).count()
    }

    /// The edits that fail the sweep: survivors, and sampled claim catches the full engine
    /// did not refute with exactly `W0818`.
    pub fn failures(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .results
            .iter()
            .filter_map(|r| match &r.outcome {
                Outcome::Survivor(why) => Some(format!("{}: {why}", r.id)),
                _ => None,
            })
            .collect();
        out.extend(
            self.engine
                .iter()
                .filter(|(_, code)| code != REFUTED)
                .map(|(id, code)| {
                    format!("{id}: the discharge of a claim-caught edit gives {code}")
                }),
        );
        out
    }

    /// One line of the table. A catch names its rung; an equivalence that leans on the
    /// invariant names it, as `mutation.rs` does.
    fn line(r: &EditResult) -> String {
        match &r.outcome {
            Outcome::IllTyped(c) => format!("{} ill-typed {c}", r.id),
            Outcome::Equivalent(c) => {
                let under = match c {
                    Certificate::SatEqual => "",
                    Certificate::InvEqual | Certificate::ExtEqual => " under inv=isa_inv",
                };
                format!("{} equivalent {} rung checked{under}", r.id, c.form())
            }
            Outcome::Caught(FULL_DISCHARGE) => {
                format!(
                    "{} caught claim rung tested by full-discharge {REFUTED}",
                    r.id
                )
            }
            Outcome::Netlist(code) => {
                format!("{} caught netlist rung tested discharge {code}", r.id)
            }
            Outcome::Caught(by) => format!("{} caught {by} rung tested", r.id),
            Outcome::Survivor(why) => format!("{} survivor {}", r.id, why.replace(' ', "_")),
        }
    }

    /// The receipt: totals, a digest of the whole per-edit table, and a line for every edit
    /// that is not a claim catch at one point.
    pub fn render(&self) -> String {
        let caught = |by| self.count(|o| matches!(o, Outcome::Caught(b) if *b == by));
        let equal = |c| self.count(|o| matches!(o, Outcome::Equivalent(x) if *x == c));
        let table: String = self.results.iter().map(|r| Self::line(r) + "\n").collect();
        let ill = self.count(|o| matches!(o, Outcome::IllTyped(_)));
        let mut out = String::from("ingot4-step-mutation 2\n");
        let _ = writeln!(out, "document warrant:{}", self.document);
        // A `mutation` line, so `check-flatten` holds the netlist it names to its source.
        let _ = writeln!(out, "mutation warrant/ingot4-isa/step {}", self.netlist);
        let _ = writeln!(out, "budget conflicts {MAX_CONFLICTS} ands {MAX_ANDS}");
        let _ = writeln!(
            out,
            "edits {} well-typed {} ill-typed {ill} caught-claim {} of-which-full-discharge {} caught-netlist {} sat-equal {} inv-equal {} ext-equal {} survivors {}",
            self.results.len(),
            self.results.len() - ill,
            caught("claim") + caught(FULL_DISCHARGE),
            caught(FULL_DISCHARGE),
            self.count(|o| matches!(o, Outcome::Netlist(_))),
            equal(Certificate::SatEqual),
            equal(Certificate::InvEqual),
            equal(Certificate::ExtEqual),
            self.count(|o| matches!(o, Outcome::Survivor(_))),
        );
        let _ = writeln!(out, "table {}", sha256_hex(table.as_bytes()));
        for (id, code) in &self.engine {
            let _ = writeln!(out, "engine {id} {code}");
        }
        for r in &self.results {
            if !matches!(r.outcome, Outcome::Caught("claim")) {
                let _ = writeln!(out, "{}", Self::line(r));
            }
        }
        out
    }
}

/// Classify every `stride`-th edit of `source`'s `isa_step` (`stride` 1: all of them).
pub fn sweep(
    source: &str,
    netlist_id: &str,
    engines: &Engines<'_>,
    stride: usize,
    budget: Budget,
) -> Result<Report, String> {
    let all = edits(source, "isa_step")?;
    let mut results = Vec::new();
    let mut engine = Vec::new();
    let mut claim_caught = 0usize;
    for edit in all.iter().step_by(stride.max(1)) {
        let outcome = judge_edit(source, edit, engines, budget)?;
        if outcome == Outcome::Caught("claim") {
            if claim_caught.is_multiple_of(ENGINE_STRIDE) {
                let text = apply(source, edit)?;
                engine.push((edit.id.clone(), engines.discharge.code(&text)));
            }
            claim_caught += 1;
        }
        results.push(EditResult {
            id: edit.id.clone(),
            outcome,
        });
    }
    Ok(Report {
        document: sha256_hex(source.as_bytes()),
        netlist: netlist_id.to_string(),
        results,
        engine,
    })
}

/// The committed sweep: [`DOCUMENT`], every edit of the catalogue, the claim at a point and in
/// full, and the CPU netlist at `W = 12`.
pub fn run() -> Result<Report, String> {
    run_strided(1)
}

/// [`run`] over every `stride`-th edit only, with the same engines and budgets. The committed
/// receipt is the sweep at stride 1; a larger stride lets a test drive this wiring quickly.
pub fn run_strided(stride: usize) -> Result<Report, String> {
    let net = crate::cpu::flat_top(12)?;
    let bytes = hnl_flat::write(&net).map_err(|e| format!("cannot write the netlist: {e:?}"))?;
    let layout = TopLayout::of(&net)?;
    let cut = hnl_aig::import(&net).map_err(|e| format!("cannot import the netlist: {e}"))?;
    let netlist = NetlistRefuter {
        cut: &cut,
        layout: &layout,
    };
    sweep(
        DOCUMENT,
        &format!("module {} netlist {}", net.top, hnl_flat::identity(&bytes)),
        &Engines {
            replay: &[&ClaimRefuter],
            discharge: &FullDischarge,
            netlist: &[&netlist],
        },
        stride,
        Budget::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_adventures_warrant_grammar::parser::ProjKey;

    /// A `match`, a list or a quantifier in a reached model is an error of the catalogue.
    /// A machine document cannot hold one that checks, so the trees are built by hand.
    #[test]
    fn a_subtree_the_catalogue_cannot_edit_is_an_error() {
        let leaf = || Expression::Literal {
            lit: Literal::Bool(true),
            span: (0, 4),
        };
        let forms = [
            Expression::List {
                elements: vec![leaf()],
                span: (0, 0),
            },
            Expression::Match {
                target: Box::new(leaf()),
                arms: Vec::new(),
                span: (0, 0),
            },
            Expression::Quantified {
                is_forall: true,
                binders: Vec::new(),
                body: Box::new(leaf()),
                span: (0, 0),
            },
        ];
        for e in &forms {
            let mut c = Catalogue {
                source: "true",
                records: Records::new(),
                signatures: Vec::new(),
                atoms: Vec::new(),
                model: "m".to_string(),
                n: 0,
                out: Vec::new(),
            };
            let got = c.walk(e);
            assert!(got.is_err_and(|w| w.contains("does not edit")));
            assert!(c.out.is_empty());
        }
    }

    /// A catalogue over the text `source`, with nothing walked yet.
    fn empty(source: &str) -> Catalogue<'_> {
        Catalogue {
            source,
            records: Records::new(),
            signatures: Vec::new(),
            atoms: Vec::new(),
            model: "m".to_string(),
            n: 0,
            out: Vec::new(),
        }
    }

    /// Every other form with no edit is an error too: an operator without a dual, unary `-`,
    /// a projection, a constant that is not a number, and a `bits`, `bit` or `extract` whose
    /// width or index is not a literal (or a constant too wide to flip bit by bit).
    #[test]
    fn a_form_with_no_edit_is_never_skipped_in_silence() {
        let yes = || Expression::Literal {
            lit: Literal::Bool(true),
            span: (0, 4),
        };
        let number = |v| Expression::Literal {
            lit: Literal::Int(v),
            span: (0, 1),
        };
        let call = |name, widths, args| Expression::Reference {
            name: QualifiedName {
                segments: vec![name],
                span: (0, 0),
            },
            widths,
            args: Some(args),
            span: (0, 0),
        };
        let mut forms: Vec<Expression<'_>> = [
            BinaryOp::Implies,
            BinaryOp::Lt,
            BinaryOp::Gt,
            BinaryOp::Le,
            BinaryOp::Ge,
            BinaryOp::Mul,
        ]
        .into_iter()
        .map(|op| Expression::Binary {
            op,
            left: Box::new(yes()),
            right: Box::new(yes()),
            span: (0, 4),
        })
        .collect();
        forms.push(Expression::Unary {
            op: UnaryOp::Neg,
            operand: Box::new(yes()),
            span: (0, 4),
        });
        forms.push(Expression::Project {
            base: Box::new(yes()),
            key: ProjKey::Index(0),
            span: (0, 4),
        });
        forms.push(Expression::Literal {
            lit: Literal::Bytes("00"),
            span: (0, 4),
        });
        let width = Width::Literal;
        forms.push(call("bits", vec![width(65)], vec![number(0)]));
        forms.push(call("bits", vec![width(4)], vec![yes()]));
        forms.push(call("bits", Vec::new(), vec![number(0)]));
        forms.push(call("bit", Vec::new(), vec![yes(), yes()]));
        forms.push(call("extract", vec![width(3)], vec![yes()]));
        for e in &forms {
            let got = empty("true").walk(e);
            assert!(
                got.as_ref().is_err_and(|w| w.contains("does not edit")),
                "{e:?}: {got:?}"
            );
        }
        // Every bit of a constant is flipped, past the sixteenth too.
        let mut c = empty("0");
        c.walk(&call("bits", vec![width(64)], vec![number(0)]))
            .expect("a 64-bit constant");
        assert_eq!(c.out.len(), 64);
        assert_eq!(c.out[63].replace[0].2, (1u64 << 63).to_string());
    }

    /// A leaf the netlist has no flops for is an error of the harness, whatever its shape.
    #[test]
    fn the_netlist_refuter_refuses_a_leaf_it_does_not_know() {
        let net = crate::cpu::flat_top(12).expect("netlist");
        let layout = TopLayout::of(&net).expect("layout");
        let cut = hnl_aig::import(&net).expect("import");
        let refuter = NetlistRefuter {
            cut: &cut,
            layout: &layout,
        };
        for (name, why) in [
            ("r16", "no such register"),
            ("stack3", "no such stack slot"),
            ("zz", "no flop for `zz`"),
            ("rx", "no flop for `rx`"),
        ] {
            let got = refuter.flops(name);
            assert!(got.as_ref().is_err_and(|e| e.contains(why)), "{got:?}");
        }
        assert_eq!(refuter.flops("cy"), Ok(vec![layout.cy]));
    }

    /// Field types resolve through aliases; a type that is not a hardware one is refused.
    #[test]
    fn field_types_resolve_or_are_refused() {
        let aliases = BTreeMap::from([("Nib".to_string(), Type::Bits(4))]);
        let named = |name| TypeExpr::Named { name, span: (0, 0) };
        assert_eq!(field_type(&named("Nib"), &aliases), Ok(Type::Bits(4)));
        assert_eq!(field_type(&named("Bool"), &aliases), Ok(Type::Bool));
        assert_eq!(
            field_type(&named("R"), &aliases),
            Ok(Type::Adt("R".to_string()))
        );
        let list = TypeExpr::List {
            inner: Box::new(named("Bool")),
            span: (0, 0),
        };
        assert!(field_type(&list, &aliases).is_err());
    }
}
