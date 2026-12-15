//! # What the Warrant tools say about a document
//!
//! Warrant text is parsed and type-checked only by `warrant-grammar`.  This module
//! calls it and reads the answer; it parses nothing itself.
//!
//! ## `claim_sha256` (VOS02 section 10.1, D-GD7)
//!
//! VER29 section 5.3 defines the identity of a claim: the SHA-256 of "the comment-free
//! token stream of the declaration, tokens joined by single spaces".  VER29 slice 2 is
//! not implemented, so the definition lives here until it is (backlog VOS-D056):
//!
//! ```text
//!   claim insert_safe:                         tokens:  claim insert_safe : forall b0 : Bool , ...
//!     forall b0: Bool, ... (                   joined:  "claim insert_safe : forall b0 : Bool , ..."
//!       a == b and                             digest:  SHA-256 of that string
//!       c == d)
//! ```
//!
//! * Comments never reach the token stream (the Warrant lexer drops them), so editing a
//!   comment changes no digest.
//! * `Indent`, `Dedent` and `Newline` are *layout*, not text, and are left out: wrapping
//!   a claim differently changes nothing the claim says.  Any change to a name, a
//!   literal, an operator or a bracket changes the digest.
//! * The tokens used are those inside the claim declaration's source span.
//!
//! Two claims with the same digest are the same text, so "this implementation carries
//! the contract's obligation" is decidable by comparing digests (R4), without anyone
//! reading Warrant.
//!
//! ## The facts a document gives the R6 checks
//!
//! [`analyze_document`] parses and type-checks the whole document and returns an
//! [`Analysis`]: every claim with its digest, the `assume` rows and where they start,
//! whether there is a `bound` row, and the *shape of `build`*: the VOS02 R6 structural
//! rule needs to know which fields of `Impl` the `build` model sets from the abstract
//! state `m` (its cone).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use coding_adventures_warrant_grammar::checker::{check_warrant, CheckedOp, Type as CheckedType};
use coding_adventures_warrant_grammar::evidence::{tuple1_field_flip_last_eligible, type_mentions};
use coding_adventures_warrant_grammar::layout::{
    capture_layout, LayoutLimits, LayoutToken, LayoutTokenKind, TokenSpan,
};
use coding_adventures_warrant_grammar::parser::{
    parse_document, AssumptionsDecl, BinaryOp, Declaration, Expression, Literal, ModelDecl, OpDecl,
    ParserLimits, TypeExpr,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

use crate::digest::sha256_hex;

/// A claim and its identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimFact {
    /// The claim's name.
    pub name: String,
    /// `claim_sha256`: 64 lowercase hex characters.
    pub sha256: String,
}

/// Which `assume` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssumeKind {
    /// `assume platform:`
    Platform,
    /// `assume environment:`
    Environment,
}

/// An `assume` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssumeFact {
    /// Which one.
    pub kind: AssumeKind,
    /// True for `none` (no rows).
    pub is_none: bool,
    /// Byte offset of its start in the document.
    pub start: usize,
}

/// What the `build` model looks like, for the structural cone rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildShape {
    /// No `model build` (or no body: it is a bound operation).
    Missing,
    /// A body that is not an application of the `Impl` constructor.
    NotConstructor,
    /// The taint walk ran out of its step budget (`TAINT_BUDGET`): no answer, which
    /// `vos-link` treats as a failure for production and `any` (fail closed).
    BudgetExhausted,
    /// A model the walk had to summarise has more than 63 parameters, more than a
    /// 64-bit mask can tell apart: no answer, so a failure for production and `any`.
    WideModel,
    /// `Impl(e0, ..., en)`: for each field argument, whether it mentions the model's
    /// parameter (the abstract state), i.e. whether the field is in the cone of `build`.
    Constructor {
        /// One entry per field, in order.
        in_cone: Vec<bool>,
    },
}

/// The signature of one `op` of a document, reduced to what "does it produce a state from a
/// state?" needs (VOS-039c, CC11).  "Mentions" means the type, RESOLVED THROUGH THE DOCUMENT'S
/// ALIASES by the evidence generator's own resolution
/// ([`coding_adventures_warrant_grammar::evidence::type_mentions`]), is `Impl` or has `Impl`
/// anywhere inside it (`model State = Impl`, `Option<Impl>`, `Result<Impl, E>`, `(Impl, U8)`,
/// `List<Impl>`): a composite is never read as "not a state", and a type the resolution cannot
/// resolve counts as one, because the safe direction for a gate is to treat what it cannot
/// classify as a state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpFact {
    /// The operation's name.
    pub name: String,
    /// The return type mentions `Impl`.
    pub returns_state: bool,
    /// How many parameters have a type that mentions `Impl`.
    pub state_params: usize,
    /// A parameter that mentions `Impl` is `inout`: the operation mutates a state in place.
    pub inout_state: bool,
    /// The exact D189 natural pair shape: parameter 0 is by-value `Impl`, no other parameter
    /// mentions `Impl` or is `inout`, and the resolved return is exactly `(Out, Impl)` with
    /// a non-state-bearing first component. This is additive metadata; the conservative
    /// `returns_state`/`state_params`/`inout_state` census above is unchanged.
    pub exact_natural_pair: bool,
    /// The generated writer accepts `tuple1-field-flip-last` for this operation's result.
    /// Meaningful only when `exact_natural_pair` is true.
    pub natural_pair_fault_eligible: bool,
}

/// What the Warrant tools found in a document that type-checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    /// Every claim, in document order.
    pub claims: Vec<ClaimFact>,
    /// Every `assume` row.
    pub assumptions: Vec<AssumeFact>,
    /// The number of `bound` declarations (a reference implementation has none).
    pub bound_declarations: usize,
    /// The field count of `record Impl`, if there is one.
    pub impl_fields: Option<usize>,
    /// The shape of `model build`.
    pub build: BuildShape,
    /// Every `op` of the document, in order (VOS-039c: CC11 derives the state-to-state
    /// operations from these, not from the bindings, which are optional).
    pub ops: Vec<OpFact>,
    /// The type of the LAST field of `record Impl` when it is a plain named type (`U8`,
    /// `Bool`, ...), `Some("")` when it is a composite (`Option<..>`, a tuple, ...), `None`
    /// without an `Impl` record.
    pub impl_last_field_type: Option<String>,
}

/// Where the Warrant tools refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarrantStage {
    /// Source admission, layout or parsing.
    Parse,
    /// The type checker.
    Check,
    /// A part that is not claims only.
    NotClaims,
}

/// A refusal by the Warrant tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarrantFailure {
    /// Which stage.
    pub stage: WarrantStage,
    /// The tool's own words (its closed error code and kind; never source text).
    pub message: String,
    /// 1-based line when the error carries a source span.
    pub line: Option<u32>,
}

impl std::fmt::Display for WarrantFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(l) => write!(f, "line {l}: {}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for WarrantFailure {}

fn line_at(text: &str, offset: usize) -> u32 {
    let end = offset.min(text.len());
    let n = text.as_bytes()[..end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1;
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `claim_sha256` of the declaration whose source span is `span`.
/// `None` when a token's span is not a slice of the source: the digest cannot be trusted,
/// so the caller fails closed instead of hashing a claim with a token missing.
fn claim_digest(tokens: &[LayoutToken<'_>], norm: &str, span: (usize, usize)) -> Option<String> {
    // Tokens are in source order, so a binary search finds the first one in the span
    // and the walk stops at the first one past it: linear in the claim, not in the
    // document.
    let first = tokens.partition_point(|t| match t.span {
        TokenSpan::Real { start, .. } => start < span.0,
        TokenSpan::Synthetic { at } => at < span.0,
    });
    let mut joined = String::new();
    for t in &tokens[first..] {
        let (start, end) = match t.span {
            TokenSpan::Real { start, end } => (start, end),
            // A synthetic layout token (Indent, Dedent, Newline): not text.
            TokenSpan::Synthetic { .. } => continue,
        };
        if start >= span.1 {
            break;
        }
        if end > span.1 {
            continue;
        }
        // The raw source slice of the token, not the lexer's `text`: the lexer drops the
        // quotes of a string literal, so `"x"` and `x` would otherwise hash alike.  For a
        // word, symbol or number the slice IS the token text, so VER29 5.3's definition
        // ("tokens joined by single spaces") is unchanged for them.
        match t.kind {
            LayoutTokenKind::Word(_)
            | LayoutTokenKind::Symbol(_)
            | LayoutTokenKind::Number(_)
            | LayoutTokenKind::Bytes(_)
            | LayoutTokenKind::Text(_) => {}
            LayoutTokenKind::Indent | LayoutTokenKind::Dedent | LayoutTokenKind::Newline => {
                continue
            }
        }
        let text = norm.get(start..end)?;
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(text);
    }
    Some(sha256_hex(joined.as_bytes()))
}

/// The refusal for a claim whose token spans are not slices of the source.
fn digest_failure(text: &str, span: (usize, usize)) -> WarrantFailure {
    refuse(
        WarrantStage::Parse,
        text,
        "a token of the claim is not a slice of the source: no claim_sha256".to_string(),
        Some(span),
    )
}

fn refuse(
    stage: WarrantStage,
    text: &str,
    message: String,
    span: Option<(usize, usize)>,
) -> WarrantFailure {
    WarrantFailure {
        stage,
        message,
        line: span.map(|s| line_at(text, s.0)),
    }
}

/// Run `f` over the parsed document (the AST borrows the source and the tokens).
fn with_parsed<R>(
    text: &str,
    f: impl FnOnce(
        &coding_adventures_warrant_grammar::parser::WarrantFile<'_>,
        &[LayoutToken<'_>],
        &str,
    ) -> Result<R, WarrantFailure>,
) -> Result<R, WarrantFailure> {
    let doc = SourceDocument::admit(text.as_bytes(), SourceLimits::default())
        .map_err(|e| refuse(WarrantStage::Parse, text, format!("{e}"), None))?;
    let tokens = capture_layout(&doc, LayoutLimits::default()).map_err(|e| {
        refuse(
            WarrantStage::Parse,
            text,
            format!("{e}"),
            e.byte_range().map(|r| (r.start, r.end)),
        )
    })?;
    let file = parse_document(&tokens, &doc, ParserLimits::default())
        .map_err(|e| refuse(WarrantStage::Parse, text, format!("{e}"), e.span()))?;
    f(&file, &tokens, doc.normalized())
}

/// The claims of an obligations (or any claim-only) block, with their digests.
///
/// The block is wrapped in a Warrant header and **parsed only**: an obligations block
/// refers to models and operations the contract and implementation blocks declare, so
/// it cannot type-check alone.  Every declaration must be a `claim`.
pub fn claims_of_block(block: &str) -> Result<Vec<ClaimFact>, WarrantFailure> {
    let text = format!("warrant vos_block v1\n{block}");
    with_parsed(&text, |file, tokens, norm| {
        let mut out = Vec::new();
        for d in &file.declarations {
            match d {
                Declaration::Claim(c) => out.push(ClaimFact {
                    name: c.name.to_string(),
                    sha256: claim_digest(tokens, norm, c.span)
                        .ok_or_else(|| digest_failure(norm, c.span))?,
                }),
                other => {
                    let span = declaration_span(other);
                    return Err(refuse(
                        WarrantStage::NotClaims,
                        &text,
                        "an obligations block holds `claim` declarations and comments, nothing else".to_string(),
                        Some(span),
                    ));
                }
            }
        }
        Ok(out)
    })
}

/// What kind of declaration a block holds (for [`declarations_of_block`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclKind {
    /// `model NAME(...) -> T = body`.
    Model,
    /// `claim NAME: ...`.
    Claim,
    /// Anything else: `record`, `variant`, `op`, `bound`, `example`, `assume`, ...
    Other,
}

/// One top-level declaration of a block: what it is, its name, and where it lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclFact {
    /// What kind.
    pub kind: DeclKind,
    /// The declared name (empty for [`DeclKind::Other`]).
    pub name: String,
    /// Byte offset of the declaration's start **in the block**.
    pub start: usize,
    /// Byte offset one past its end **in the block**.
    pub end: usize,
    /// A `model` with a body (a model without one is a bound operation's stand-in).
    pub has_body: bool,
}

/// The top-level declarations of a block, with their byte spans **in the block**, by the
/// Warrant parser (nothing is scanned).
///
/// `vos-link check-contract` replaces a model of the contract block by the declaration of a
/// mutant part, **by span**: a text search for "the same line" could replace the wrong place
/// or fail silently, a parsed span cannot.  The block is wrapped in a header and parsed only
/// (it need not type-check alone).  A block whose normalised text differs from its bytes is
/// refused, because then a span would not index the block; an admitted part is LF-only ASCII,
/// so this never fires for one.
pub fn declarations_of_block(block: &str) -> Result<Vec<DeclFact>, WarrantFailure> {
    let header = "warrant vos_block v1\n";
    let text = format!("{header}{block}");
    with_parsed(&text, |file, _tokens, norm| {
        if norm != text {
            return Err(refuse(
                WarrantStage::Parse,
                &text,
                "the block's normalised text differs from its bytes: its spans would not index it"
                    .to_string(),
                None,
            ));
        }
        let mut out = Vec::new();
        for d in &file.declarations {
            let (start, end) = declaration_span(d);
            let (kind, name, has_body) = match d {
                Declaration::Model(m) => (DeclKind::Model, m.name.to_string(), m.body.is_some()),
                Declaration::Claim(c) => (DeclKind::Claim, c.name.to_string(), false),
                _ => (DeclKind::Other, String::new(), false),
            };
            out.push(DeclFact {
                kind,
                name,
                start: start.saturating_sub(header.len()),
                end: end.saturating_sub(header.len()),
                has_body,
            });
        }
        Ok(out)
    })
}

fn declaration_span(d: &Declaration<'_>) -> (usize, usize) {
    match d {
        Declaration::Model(x) => x.span,
        Declaration::Error(x) => x.span,
        Declaration::Op(x) => x.span,
        Declaration::Example(x) => x.span,
        Declaration::Claim(x) => x.span,
        Declaration::Assumptions(AssumptionsDecl::Platform { span, .. })
        | Declaration::Assumptions(AssumptionsDecl::Environment { span, .. }) => *span,
        Declaration::Labels(x) => x.span,
        Declaration::Input(x) => x.span,
        Declaration::Bound(x) => x.span,
        Declaration::Record(x) => x.span,
        Declaration::Variant(x) => x.span,
        Declaration::Vectors(x) => x.span,
        Declaration::Ensures(x) => x.span,
        // VER04y: these two arms exist only for exhaustiveness.  `with_parsed` reads the
        // block through the ordinary parser, which refuses `machine` and `refines` with
        // W0814 before any declaration is listed, so no parsed block reaches them (the
        // unit test below reaches them with a hand-built declaration).
        Declaration::Machine(x) => x.span,
        Declaration::Refines(x) => x.span,
    }
}

/// The names a Warrant document declares: its `claim`s and its `example`s, in document
/// order.  The document is **parsed only** (type-checking is `check-doc`'s); this is what
/// `vos-link check-component` binds the evidence manifest and the sabotage plan to
/// (VOS-039a), so the claim set comes from the generated document, never from a BUILD file.
pub fn declared_names(text: &str) -> Result<(Vec<String>, Vec<String>), WarrantFailure> {
    with_parsed(text, |file, _tokens, _norm| {
        let mut claims = Vec::new();
        let mut examples = Vec::new();
        for d in &file.declarations {
            match d {
                Declaration::Claim(c) => claims.push(c.name.to_string()),
                Declaration::Example(e) => examples.push(e.name.to_string()),
                _ => {}
            }
        }
        Ok((claims, examples))
    })
}

/// The module name in a Warrant document's parsed header.
///
/// `vos-link gen-build` uses this exact parsed value when it constructs the
/// positive TAP id for a sabotage target; it must not infer the identity from
/// a package or file name.
pub fn document_module(text: &str) -> Result<String, WarrantFailure> {
    with_parsed(text, |file, _tokens, _norm| Ok(file.name.to_string()))
}

/// One `metric <= bound` row of a `bound OP:` declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundFact {
    /// The operation the `bound` declaration names.
    pub op: String,
    /// The metric (`steps`, `heap`, `depth`, ...), as written.
    pub metric: String,
    /// The bound, **only when the expression is a plain integer literal**.  Anything else
    /// (a name, a sum, a parenthesised number, a typed literal) is `None`: the tool cannot
    /// know its value, and a caller that compares it with a ceiling must treat `None` as a
    /// failure, never as zero (fail closed).
    pub value: Option<u64>,
}

/// The operations and `bound` rows of a document (VOS-039b-2b, `check-component` CC09).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundFacts {
    /// Every `op` declaration's name, in document order.
    pub ops: Vec<String>,
    /// Every row of every `bound` declaration, in document order.
    pub rows: Vec<BoundFact>,
}

/// The `op` names and `bound` rows of a document, read from the **parsed** tree.
///
/// ```text
///   op insert_img(s: Impl, t: U8) -> Impl       ops:  ["insert_img", ...]
///   bound insert_img:                           rows: [("insert_img", "steps", Some(160)),
///     steps <= 160                                     ("insert_img", "heap",  Some(0))]
///     heap <= 0
/// ```
///
/// The document is parsed only (type-checking is `check-doc`'s), as in [`declared_names`].
/// A bound is `Some` only for an unsuffixed integer literal ([`Literal::Int`]) or a `u64`
/// or `u8` literal; everything else is `None` (see [`BoundFact::value`]).
pub fn bound_facts(text: &str) -> Result<BoundFacts, WarrantFailure> {
    with_parsed(text, |file, _tokens, _norm| {
        let mut out = BoundFacts {
            ops: Vec::new(),
            rows: Vec::new(),
        };
        for d in &file.declarations {
            match d {
                Declaration::Op(o) => out.ops.push(o.name.to_string()),
                Declaration::Bound(b) => {
                    for r in &b.rows {
                        let value = match &r.bound {
                            Expression::Literal {
                                lit: Literal::Int(n) | Literal::U64(n),
                                ..
                            } => Some(*n),
                            Expression::Literal {
                                lit: Literal::U8(n),
                                ..
                            } => Some(u64::from(*n)),
                            _ => None,
                        };
                        out.rows.push(BoundFact {
                            op: b.name.to_string(),
                            metric: r.name.to_string(),
                            value,
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    })
}

/// For each claim of a parsed document, which of `ops` its body calls, in the order first met.
///
/// The claim's **parsed expression** is walked (a text scan was bypassable: `--` inside a
/// string literal cut the line and hid a call).  A call is a single-segment reference with an
/// argument list whose name is in `ops`, anywhere in the body, comments and strings being
/// invisible to a tree.  `vos-link` uses it to require that every claim that calls a bound
/// operation is attacked by a sabotage control (VOS-039a review M3).  It does NOT follow a
/// call into a `model` body, so M3 relies on models being operation-free (the document's
/// type check refuses an operation call in a model today; the transitive closure is VOS-D108).
pub fn claim_calls(
    text: &str,
    ops: &[String],
) -> Result<Vec<(String, Vec<String>)>, WarrantFailure> {
    with_parsed(text, |file, _tokens, _norm| {
        let mut out = Vec::new();
        for d in &file.declarations {
            if let Declaration::Claim(c) = d {
                let mut found = Vec::new();
                calls_in(&c.body, ops, &mut found);
                out.push((c.name.to_string(), found));
            }
        }
        Ok(out)
    })
}

/// For each example of a parsed document, which of `ops` its body calls.
///
/// This is the example counterpart to [`claim_calls`], used when a targeted
/// sabotage entry names an example rather than an exhaustive claim.
pub fn example_calls(
    text: &str,
    ops: &[String],
) -> Result<Vec<(String, Vec<String>)>, WarrantFailure> {
    with_parsed(text, |file, _tokens, _norm| {
        let mut out = Vec::new();
        for d in &file.declarations {
            if let Declaration::Example(e) = d {
                let mut found = Vec::new();
                calls_in(&e.body, ops, &mut found);
                out.push((e.name.to_string(), found));
            }
        }
        Ok(out)
    })
}

/// Collect the members of `ops` called inside `e`.
fn calls_in(e: &Expression<'_>, ops: &[String], out: &mut Vec<String>) {
    match e {
        Expression::Quantified { body, .. } => calls_in(body, ops, out),
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            for x in [condition, then_branch, else_branch] {
                calls_in(x, ops, out);
            }
        }
        Expression::Match { target, arms, .. } => {
            calls_in(target, ops, out);
            for a in arms {
                calls_in(&a.body, ops, out);
            }
        }
        Expression::Binary { left, right, .. } => {
            calls_in(left, ops, out);
            calls_in(right, ops, out);
        }
        Expression::Unary { operand, .. } => calls_in(operand, ops, out),
        Expression::Literal { .. } => {}
        Expression::List { elements, .. } | Expression::Tuple { elements, .. } => {
            for x in elements {
                calls_in(x, ops, out);
            }
        }
        Expression::Reference { name, args, .. } => {
            if let Some(args) = args {
                if let [one] = name.segments.as_slice() {
                    if ops.iter().any(|o| o == one) && !out.iter().any(|o| o == one) {
                        out.push((*one).to_string());
                    }
                }
                for x in args {
                    calls_in(x, ops, out);
                }
            }
        }
        Expression::Grouped { inner, .. } => calls_in(inner, ops, out),
        Expression::Project { base, .. } => calls_in(base, ops, out),
    }
}

/// Parse and type-check a whole document with `warrant-grammar` and report what the
/// R6 checks need.
pub fn analyze_document(text: &str) -> Result<Analysis, WarrantFailure> {
    analyze_document_with_budget(text, TAINT_BUDGET)
}

/// [`analyze_document`] with an explicit step budget for the taint walk (tests use a tiny
/// one to exercise the give-up path).
pub fn analyze_document_with_budget(text: &str, budget: u64) -> Result<Analysis, WarrantFailure> {
    with_parsed(text, |file, tokens, norm| {
        let checked = check_warrant(file)
            .map_err(|e| refuse(WarrantStage::Check, text, format!("{e:?}"), None))?;
        let models: HashMap<&str, &ModelDecl<'_>> = file
            .declarations
            .iter()
            .filter_map(|d| match d {
                Declaration::Model(m) => Some((m.name, m)),
                _ => None,
            })
            .collect();
        let taint = Taint::new(models, norm, budget);
        let mut a = Analysis {
            claims: Vec::new(),
            assumptions: Vec::new(),
            bound_declarations: 0,
            impl_fields: None,
            build: BuildShape::Missing,
            ops: Vec::new(),
            impl_last_field_type: None,
        };
        for d in &file.declarations {
            match d {
                Declaration::Claim(c) => a.claims.push(ClaimFact {
                    name: c.name.to_string(),
                    sha256: claim_digest(tokens, norm, c.span)
                        .ok_or_else(|| digest_failure(norm, c.span))?,
                }),
                Declaration::Assumptions(AssumptionsDecl::Platform { rows, span }) => {
                    a.assumptions.push(AssumeFact {
                        kind: AssumeKind::Platform,
                        is_none: rows.is_empty(),
                        start: span.0,
                    })
                }
                Declaration::Assumptions(AssumptionsDecl::Environment { rows, span }) => {
                    a.assumptions.push(AssumeFact {
                        kind: AssumeKind::Environment,
                        is_none: rows.is_empty(),
                        start: span.0,
                    })
                }
                Declaration::Bound(_) => a.bound_declarations += 1,
                Declaration::Record(r) if r.name == "Impl" => {
                    a.impl_fields = Some(r.fields.len());
                    a.impl_last_field_type = r.fields.last().map(|f| match &f.ty {
                        TypeExpr::Named { name, .. } => (*name).to_string(),
                        _ => String::new(),
                    });
                }
                Declaration::Op(o) => {
                    let checked_op = checked.operations.get(o.name);
                    let exact_natural_pair = checked_op
                        .is_some_and(|checked_op| exact_natural_pair(file, o, checked_op));
                    a.ops.push(OpFact {
                        name: o.name.to_string(),
                        returns_state: type_mentions(file, &o.return_type, "Impl"),
                        state_params: o
                            .params
                            .iter()
                            .filter(|p| type_mentions(file, &p.param_type, "Impl"))
                            .count(),
                        inout_state: o
                            .params
                            .iter()
                            .any(|p| p.inout && type_mentions(file, &p.param_type, "Impl")),
                        exact_natural_pair,
                        natural_pair_fault_eligible: exact_natural_pair
                            && tuple1_field_flip_last_eligible(file, o),
                    })
                }
                Declaration::Model(m) if m.name == "build" => {
                    a.build =
                        build_shape(&taint, m.params.first().map(|p| p.name), m.body.as_ref());
                }
                _ => {}
            }
        }
        Ok(a)
    })
}

/// D189's narrow signature classification. The type checker supplies the alias-resolved
/// signature. The source AST is consulted only for `inout` mode and for proving that the
/// first tuple component does not contain `Impl` through a record or alias.
fn exact_natural_pair(
    file: &coding_adventures_warrant_grammar::parser::WarrantFile<'_>,
    source: &OpDecl<'_>,
    checked: &CheckedOp,
) -> bool {
    if source.params.len() != checked.params.len()
        || source.params.is_empty()
        || source.params.iter().any(|parameter| parameter.inout)
        || !matches!(checked.params.first().map(|(_, ty)| ty), Some(CheckedType::Adt(name)) if name == "Impl")
        || source.params[1..]
            .iter()
            .any(|parameter| type_mentions(file, &parameter.param_type, "Impl"))
    {
        return false;
    }

    let Some(out_source) = tuple_first_component(file, &source.return_type, 0) else {
        return false;
    };
    let CheckedType::Tuple(returned) = &checked.return_type else {
        return false;
    };
    returned.len() == 2
        && matches!(&returned[1], CheckedType::Adt(name) if name == "Impl")
        && !matches!(&returned[0], CheckedType::Tuple(_))
        && !matches!(out_source, TypeExpr::Tuple { .. })
        && !type_mentions(file, out_source, "Impl")
}

/// Follow only checked, nullary type aliases whose target ultimately resolves to a tuple.
/// The result tuple's arity and component types are independently confirmed by `CheckedOp`.
fn tuple_first_component<'f, 'src>(
    file: &'f coding_adventures_warrant_grammar::parser::WarrantFile<'src>,
    ty: &'f TypeExpr<'src>,
    depth: usize,
) -> Option<&'f TypeExpr<'src>> {
    if depth >= 64 {
        return None;
    }
    match ty {
        TypeExpr::Tuple { elems, .. } if elems.len() == 2 => Some(&elems[0]),
        TypeExpr::Named { name, .. } => file.declarations.iter().find_map(|declaration| {
            let Declaration::Model(alias) = declaration else {
                return None;
            };
            (alias.name == *name && alias.params.is_empty() && alias.body.is_none())
                .then(|| tuple_first_component(file, &alias.target_type, depth + 1))
                .flatten()
        }),
        _ => None,
    }
}

/// The facts the taint walk needs: the document's `model` declarations (to see through a
/// call), its source (to compare two sub-expressions by text), a memo of per-model
/// summaries and a step budget.
struct Taint<'a, 'b> {
    models: HashMap<&'b str, &'b ModelDecl<'a>>,
    src: &'b str,
    /// For each model already summarised: bit `j` is set when its value depends on its
    /// parameter `j`.  `None` while the model is being summarised (a recursion guard).
    summaries: RefCell<HashMap<String, Option<u64>>>,
    /// Steps left.  Exhaustion makes the walk give up, which the caller reports as a
    /// failure for production and `any` crates (fail closed).
    budget: Cell<u64>,
    exhausted: Cell<bool>,
    /// Set when a model with more than [`MAX_MODEL_PARAMS`] parameters is met.
    too_wide: Cell<bool>,
}

/// The most parameters of one model the walk can tell apart (one bit each, bit 63 spare).
/// A model with more is refused, not approximated: sharing a bit would let a dependence
/// on a later parameter hide behind an earlier one, the permissive direction.
pub const MAX_MODEL_PARAMS: usize = 63;

/// The default step budget of the taint walk.  With per-model summaries the work is
/// linear in the document, so a real document is far below it (the Warrant token budget
/// of 65,536 bounds the nodes); it exists so no input can cost more than this.
pub const TAINT_BUDGET: u64 = 1_000_000;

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

fn is_zero(e: &Expression<'_>) -> bool {
    match e {
        Expression::Grouped { inner, .. } => is_zero(inner),
        Expression::Literal { lit, .. } => matches!(
            lit,
            Literal::U8(0) | Literal::U64(0) | Literal::Int(0) | Literal::Fixed(_, 0)
        ),
        _ => false,
    }
}

fn is_false(e: &Expression<'_>) -> bool {
    match e {
        Expression::Grouped { inner, .. } => is_false(inner),
        Expression::Literal { lit, .. } => matches!(lit, Literal::Bool(false)),
        _ => false,
    }
}

impl<'a, 'b> Taint<'a, 'b> {
    fn new(models: HashMap<&'b str, &'b ModelDecl<'a>>, src: &'b str, budget: u64) -> Self {
        Taint {
            models,
            src,
            summaries: RefCell::new(HashMap::new()),
            budget: Cell::new(budget),
            exhausted: Cell::new(false),
            too_wide: Cell::new(false),
        }
    }

    /// The source text of an expression with its whitespace removed.
    fn text(&self, e: &Expression<'_>) -> String {
        let (a, b) = span_of(e);
        self.src
            .get(a..b)
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    fn same(&self, a: &Expression<'_>, b: &Expression<'_>) -> bool {
        let t = self.text(a);
        !t.is_empty() && t == self.text(b)
    }

    /// The bit of parameter `j`.  Callers have refused every model with more than
    /// [`MAX_MODEL_PARAMS`] parameters, so `j` is below 63 in every walk whose answer is used.
    fn bit(j: usize) -> u64 {
        // Past 63 only after `too_wide` is set, whose answer replaces this one.
        u32::try_from(j)
            .ok()
            .and_then(|j| 1u64.checked_shl(j))
            .unwrap_or(0)
    }

    /// Which parameters (a bit per index of `params`) does the VALUE of `e` depend on?
    /// A mention is not enough (VOS02 10.1, D-GD8): a mention does not count when it is
    ///
    /// * an operand of `and`, `bit_and` or `*` whose other operand is a literal zero or
    ///   `false` (the result is constant),
    /// * the two operands of `x - x` or `bit_xor(x, x)` (the text is identical),
    /// * an argument to a `model` whose value does not depend on that parameter.
    ///
    /// A model's dependence is computed ONCE (`summary`) and memoised, so a model called
    /// many times, or a chain of models each calling the next several times, costs one
    /// walk per model and not one per call.  Still evaded, by design of a syntactic walk:
    /// see VOS02 10.1 for the list.
    fn deps(&self, e: &Expression<'_>, params: &[&str]) -> u64 {
        let left = self.budget.get();
        if left == 0 {
            self.exhausted.set(true);
            return 0;
        }
        self.budget.set(left - 1);
        match e {
            Expression::Literal { .. } => 0,
            Expression::Grouped { inner, .. } => self.deps(inner, params),
            Expression::Unary { operand, .. } => self.deps(operand, params),
            Expression::Project { base, .. } => self.deps(base, params),
            Expression::Binary {
                op, left, right, ..
            } => {
                match op {
                    BinaryOp::And if is_false(left) || is_false(right) => return 0,
                    BinaryOp::Mul if is_zero(left) || is_zero(right) => return 0,
                    BinaryOp::Sub if self.same(left, right) => return 0,
                    _ => {}
                }
                self.deps(left, params) | self.deps(right, params)
            }
            Expression::Conditional {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                self.deps(condition, params)
                    | self.deps(then_branch, params)
                    | self.deps(else_branch, params)
            }
            Expression::Match { target, arms, .. } => {
                arms.iter().fold(self.deps(target, params), |m, a| {
                    m | self.deps(&a.body, params)
                })
            }
            Expression::Tuple { elements, .. } | Expression::List { elements, .. } => {
                elements.iter().fold(0, |m, x| m | self.deps(x, params))
            }
            Expression::Quantified { body, .. } => self.deps(body, params),
            Expression::Reference { name, args, .. } => {
                if let Some(j) = params.iter().position(|p| name.segments.first() == Some(p)) {
                    return Self::bit(j);
                }
                let Some(args) = args else { return 0 };
                let all = |this: &Self| args.iter().fold(0, |m, a| m | this.deps(a, params));
                let [fname] = name.segments.as_slice() else {
                    return all(self);
                };
                match *fname {
                    "bit_and" if args.iter().any(is_zero) => return 0,
                    "bit_xor" if args.len() == 2 && self.same(&args[0], &args[1]) => return 0,
                    _ => {}
                }
                if self.models.contains_key(fname) {
                    let summary = self.summary(fname);
                    return args
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| summary & Self::bit(*i) != 0)
                        .fold(0, |m, (_, a)| m | self.deps(a, params));
                }
                all(self)
            }
        }
    }

    /// The parameters of model `name` its value depends on, computed once.  A model that
    /// is being summarised when it is asked for again (a cycle the checker should have
    /// refused) counts as depending on everything: conservative for the cone.
    fn summary(&self, name: &str) -> u64 {
        match self.summaries.borrow().get(name) {
            Some(Some(m)) => return *m,
            Some(None) => return u64::MAX,
            None => {}
        }
        let Some(model) = self.models.get(name).copied() else {
            return u64::MAX;
        };
        if model.params.len() > MAX_MODEL_PARAMS {
            self.too_wide.set(true);
            return u64::MAX;
        }
        self.summaries.borrow_mut().insert(name.to_string(), None);
        let params: Vec<&str> = model.params.iter().map(|p| p.name).collect();
        let m = model.body.as_ref().map_or(0, |b| self.deps(b, &params));
        self.summaries
            .borrow_mut()
            .insert(name.to_string(), Some(m));
        m
    }
}

/// The cone of `build`: which constructor arguments depend on the abstract state.
fn build_shape(
    t: &Taint<'_, '_>,
    param: Option<&str>,
    body: Option<&Expression<'_>>,
) -> BuildShape {
    let (Some(param), Some(mut body)) = (param, body) else {
        return BuildShape::Missing;
    };
    // `build(m) = ( Impl(...) )`: the parentheses are a Grouped node.
    while let Expression::Grouped { inner, .. } = body {
        body = inner;
    }
    let Expression::Reference {
        name,
        args: Some(args),
        ..
    } = body
    else {
        return BuildShape::NotConstructor;
    };
    if name.segments.as_slice() != ["Impl"] {
        return BuildShape::NotConstructor;
    }
    let in_cone: Vec<bool> = args.iter().map(|arg| t.deps(arg, &[param]) != 0).collect();
    if t.too_wide.get() {
        return BuildShape::WideModel;
    }
    if t.exhausted.get() {
        return BuildShape::BudgetExhausted;
    }
    BuildShape::Constructor { in_cone }
}

#[cfg(test)]
mod machine_span_tests {
    use super::declaration_span;
    use coding_adventures_warrant_grammar::parser::{Declaration, MachineDecl, RefinesDecl};

    #[test]
    fn a_hand_built_machine_or_refines_has_its_own_span() {
        let m = Declaration::Machine(MachineDecl {
            name: "M",
            rows: Vec::new(),
            span: (3, 9),
        });
        let r = Declaration::Refines(RefinesDecl {
            name: "r",
            rows: Vec::new(),
            span: (10, 20),
        });
        assert_eq!(declaration_span(&m), (3, 9));
        assert_eq!(declaration_span(&r), (10, 20));
    }
}
