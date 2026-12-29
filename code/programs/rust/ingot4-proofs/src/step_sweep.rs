//! # The mutation sweep of the Ingot-4 `step` model: `receipts/step-mutation.txt`
//!
//! `mutation.rs` asks, of every single-gate edit of the **netlist**, whether a claim notices.
//! This module asks the same of every single edit of the **specification**: the Warrant ISA
//! machine `isa_step` of `code/specs/hardware/ingot4-isa.warrant` (VER04y section 13,
//! slice 9). A specification edit that nothing notices is a rule of the instruction set that
//! no evidence constrains.
//!
//! ## What an edit is
//!
//! One small change to the text of a model that `isa_step` reaches: `==` for `!=`, `+` for
//! `-`, a negated or stuck condition, exchanged branches or arguments, one flipped literal
//! bit, a neighbouring register, and so on ([`edits`] is the whole catalogue). The edits are
//! a pure function of the document, in document order.
//!
//! ## How each edit is classified
//!
//! ```text
//!   edit --> parse and check ----- refused ------------------------------> ill-typed
//!              |
//!        miter: step(s, e) != step'(s, e)          (bit-blast both over the same variables)
//!              |-- UNSAT (DRAT checked) -----------------------> equivalent: sat-equal
//!              |-- UNSAT where isa_inv(s) ---------------------> equivalent: inv-equal
//!              |-- UNSAT also where e is what `ext` produces --> equivalent: ext-equal
//!              |-- budget ran out -----------------------------> SURVIVOR
//!              `-- SAT: a witness (s, e), confirmed by the evaluator
//!                      |-- the edited document's own claim fails there  --> caught: claim
//!                      |-- the CPU netlist, run from s, disagrees       --> caught: netlist
//!                      `-- neither                                      --> SURVIVOR
//! ```
//!
//! A **survivor** is a failure of the sweep: an edit that is neither caught nor shown
//! equivalent. A budget that runs out is a survivor, never a catch.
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
//! ## Why there are two refuters
//!
//! The claim of the document is that a clock-per-byte micro-architecture refines the ISA
//! machine. Most edits of an ISA rule break it. But the two machines **share** model text
//! (`hi`, `lo`, `carry_bit`, `add5`, `jcn_any`, `two_byte`): an edit there changes both
//! sides, and the claim can still hold. Those edits are refuted by the CPU **netlist**, which
//! shares no text with the document: the witness state is loaded into its flip-flops, it is
//! clocked through the instruction, and what it holds afterwards is compared with what the
//! edited model says. Before that comparison counts, the netlist must agree with the
//! **unedited** model at the same point; if it does not, the harness is wrong and the sweep
//! stops with an error.
//!
//! Both refutations are concrete runs of one point, so neither trusts a solver.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

use bit_blaster::aig::Edge;
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::Cnf;
use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::checker::{CheckedWarrantModule, FlatLeaf};
use coding_adventures_warrant_grammar::codegen::EvalValue;
use coding_adventures_warrant_grammar::parser::{
    BinaryOp, Declaration, Expression, Literal, ModelDecl, UnaryOp, WarrantFile, Width,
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
/// Every this-many-th claim-caught edit is also run through the full discharge engine.
pub const ENGINE_STRIDE: usize = 64;

const ISA: &str = "Ingot4Isa";
const CLAIM: &str = "step";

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

/// The record fields of the document: record name to `(field, type text)`.
type Fields = BTreeMap<String, Vec<(String, String)>>;

struct Catalogue<'s> {
    source: &'s str,
    fields: Fields,
    /// The record of each parameter of the model being walked.
    params: BTreeMap<String, String>,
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

    /// The dual of the operator written between the two operands.
    fn binary(
        &mut self,
        op: BinaryOp,
        left: &Expression<'_>,
        right: &Expression<'_>,
    ) -> Result<(), String> {
        let (from, to) = match op {
            BinaryOp::Eq => ("==", "!="),
            BinaryOp::NotEq => ("!=", "=="),
            BinaryOp::And => ("and", "or"),
            BinaryOp::Or => ("or", "and"),
            BinaryOp::Add => ("+", "-"),
            BinaryOp::Sub => ("-", "+"),
            // No other operator exists on hardware values.
            _ => return Ok(()),
        };
        let gap = (span(left).1, span(right).0);
        let between = self.text(gap)?;
        let at = between
            .find(from)
            .ok_or_else(|| format!("`{from}` is not between its operands in `{}`", self.model))?;
        let lo = gap.0 + at;
        self.one("dual", (lo, lo + from.len()), to);
        Ok(())
    }

    /// Another field of the same type, the next one in declaration order.
    fn neighbour(&mut self, segments: &[&str], s: (usize, usize)) {
        let [base, field] = segments else { return };
        let Some(fields) = self.params.get(*base).and_then(|r| self.fields.get(r)) else {
            return;
        };
        let Some(at) = fields.iter().position(|(n, _)| n == field) else {
            return;
        };
        let ty = &fields[at].1;
        let next = (1..fields.len())
            .map(|k| &fields[(at + k) % fields.len()])
            .find(|(_, t)| t == ty);
        if let Some((name, _)) = next {
            let text = format!("{base}.{name}");
            self.one("field", s, text);
        }
    }

    fn reference(
        &mut self,
        segments: &[&str],
        widths: &[Width<'_>],
        args: &[Expression<'_>],
        s: (usize, usize),
    ) -> Result<(), String> {
        let name = segments.join(".");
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
        match (name.as_str(), widths, args) {
            // `bits<W>(n)`: each bit of the constant flipped on its own.
            ("bits", [Width::Literal(w)], [a]) => {
                if let Some(v) = number(a) {
                    for k in 0..(*w).min(16) {
                        self.one("literal", span(a), (v ^ (1 << k)).to_string());
                    }
                }
            }
            // `bit(x, k)`: the index moved by one each way (the checker refuses a bad one).
            ("bit", [], [_, k]) => {
                if let Some(v) = number(k) {
                    if v > 0 {
                        self.one("index", span(k), (v - 1).to_string());
                    }
                    self.one("index", span(k), (v + 1).to_string());
                }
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
            _ => {
                if args.is_empty() {
                    self.neighbour(segments, s);
                } else {
                    for pair in args.windows(2) {
                        self.exchange("swap-args", span(&pair[0]), span(&pair[1]))?;
                    }
                }
            }
        }
        Ok(())
    }

    fn walk(&mut self, e: &Expression<'_>) -> Result<(), String> {
        match e {
            Expression::Conditional {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let c = span(condition);
                let text = self.text(c)?;
                self.one("negate", c, format!("not ({text})"));
                self.one("stuck-true", c, "true");
                self.one("stuck-false", c, "false");
                self.exchange("swap-branches", span(then_branch), span(else_branch))?;
            }
            Expression::Binary {
                op, left, right, ..
            } => self.binary(*op, left, right)?,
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
                let args = args.as_deref().unwrap_or(&[]);
                self.reference(&name.segments, widths, args, *s)?;
                // The literal of `bits<W>(n)` and the index of `bit` are handled above.
                if matches!(name.segments.as_slice(), ["bits"]) {
                    return Ok(());
                }
            }
            _ => {}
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

/// The text of a type, as far as two field types need comparing.
fn type_text(t: &impl std::fmt::Debug) -> String {
    // Spans are part of the debug form; drop them so equal types print equally.
    let s = format!("{t:?}");
    s.split("span:").next().unwrap_or_default().to_string()
}

/// Every edit of the models `root` reaches, in document order.
pub fn edits(source: &str, root: &str) -> Result<Vec<Edit>, String> {
    let found = with_document(source.as_bytes(), |file, _| {
        let models = model_map(file);
        if !models.contains_key(root) {
            return Err(format!("the document has no model `{root}`"));
        }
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
        let fields: Fields = file
            .declarations
            .iter()
            .filter_map(|d| match d {
                Declaration::Record(r) => Some((
                    r.name.to_string(),
                    r.fields
                        .iter()
                        .map(|f| (f.name.to_string(), type_text(&f.ty)))
                        .collect(),
                )),
                _ => None,
            })
            .collect();
        let mut c = Catalogue {
            source,
            fields,
            params: BTreeMap::new(),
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
            c.params = m
                .params
                .iter()
                .filter_map(|p| {
                    let text = format!("{:?}", p.param_type);
                    let record = c.fields.keys().find(|r| text.contains(&format!("\"{r}\"")));
                    record.map(|r| (p.name.to_string(), r.clone()))
                })
                .collect();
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

// --------------------------------------------------------------------- the sweep --

/// What became of one edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The checker refuses the edited document: not a model, so not an edit of the model.
    IllTyped(String),
    /// Equivalent, with a DRAT-checked certificate.
    Equivalent(Certificate),
    /// Refuted at a confirmed witness by the named refuter.
    Caught(&'static str),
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

/// Classify one edit of `source`.
pub fn judge_edit(
    source: &str,
    edit: &Edit,
    refuters: &[&dyn Refuter],
    budget: Budget,
) -> Result<Outcome, String> {
    let text = apply(source, edit)?;
    let run = with_document(source.as_bytes(), |file, checked| {
        let inner = with_document(text.as_bytes(), |edited, echecked| {
            let found = match miter((file, checked), (edited, echecked), budget)? {
                Miter::Equal(c) => return Ok(Outcome::Equivalent(c)),
                Miter::NoVerdict(why) => return Ok(Outcome::Survivor(why)),
                Miter::Differs(model) => model,
            };
            let mut w = witness_of(&found)?;
            w.original = step_of(file, checked, &w)?;
            w.edited = step_of(edited, echecked, &w)?;
            if w.original == w.edited {
                return Ok(Outcome::Survivor(
                    "the evaluator does not confirm the solver's witness".to_string(),
                ));
            }
            for r in refuters {
                if r.refutes(edited, echecked, &w)? {
                    return Ok(Outcome::Caught(r.name()));
                }
            }
            Ok(Outcome::Survivor(format!(
                "differs at b1={:#04x} b2={:#04x} and nothing refutes it",
                w.b1, w.b2
            )))
        });
        match inner {
            Ok(r) => r,
            // The parser or the checker refused the edited text.
            Err(d) => Ok(Outcome::IllTyped(d.code)),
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
    /// `(edit, code)` for each sampled claim-caught edit run through `discharge_document`.
    pub engine: Vec<(String, String)>,
}

impl Report {
    /// How many outcomes satisfy `f`.
    pub fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.results.iter().filter(|r| f(&r.outcome)).count()
    }

    /// The edits that fail the sweep: survivors, and sampled claim catches the full engine
    /// did not refuse.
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
                .filter(|(_, code)| code == "ok")
                .map(|(id, _)| format!("{id}: the full discharge accepts a claim-caught edit")),
        );
        out
    }

    fn line(r: &EditResult) -> String {
        match &r.outcome {
            Outcome::IllTyped(c) => format!("{} ill-typed {c}", r.id),
            Outcome::Equivalent(c) => format!("{} equivalent {} rung checked", r.id, c.form()),
            Outcome::Caught(by) => format!("{} caught {by}", r.id),
            Outcome::Survivor(why) => format!("{} survivor {}", r.id, why.replace(' ', "_")),
        }
    }

    /// The receipt: totals, a digest of the whole per-edit table, and a line for every edit
    /// that is not a plain claim catch.
    pub fn render(&self) -> String {
        let caught = |by| self.count(|o| matches!(o, Outcome::Caught(b) if *b == by));
        let equal = |c| self.count(|o| matches!(o, Outcome::Equivalent(x) if *x == c));
        let table: String = self.results.iter().map(|r| Self::line(r) + "\n").collect();
        let ill = self.count(|o| matches!(o, Outcome::IllTyped(_)));
        let mut out = String::from("ingot4-step-mutation 1\n");
        let _ = writeln!(out, "document warrant:{}", self.document);
        // A `mutation` line, so `check-flatten` holds the netlist it names to its source.
        let _ = writeln!(out, "mutation warrant/ingot4-isa/step {}", self.netlist);
        let _ = writeln!(out, "budget conflicts {MAX_CONFLICTS} ands {MAX_ANDS}");
        let _ = writeln!(
            out,
            "edits {} ill-typed {ill} caught-claim {} caught-netlist {} sat-equal {} inv-equal {} ext-equal {} survivors {}",
            self.results.len() - ill,
            caught("claim"),
            caught("netlist"),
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
    refuters: &[&dyn Refuter],
    stride: usize,
    budget: Budget,
) -> Result<Report, String> {
    let all = edits(source, "isa_step")?;
    let mut results = Vec::new();
    let mut engine = Vec::new();
    let mut claim_caught = 0usize;
    for edit in all.iter().step_by(stride.max(1)) {
        let outcome = judge_edit(source, edit, refuters, budget)?;
        if outcome == Outcome::Caught("claim") {
            if claim_caught.is_multiple_of(ENGINE_STRIDE) {
                let text = apply(source, edit)?;
                let limits = DischargeLimits::default();
                let code = match discharge_document(text.as_bytes(), CLAIM, &limits) {
                    Ok(_) => "ok".to_string(),
                    Err(d) => d.code,
                };
                engine.push((edit.id.clone(), code));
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

/// The committed sweep: [`DOCUMENT`], every edit, both refuters, the CPU netlist at `W = 12`.
pub fn run() -> Result<Report, String> {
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
        &[&ClaimRefuter, &netlist],
        1,
        Budget::default(),
    )
}
