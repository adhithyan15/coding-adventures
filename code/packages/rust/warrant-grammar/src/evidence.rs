//! # Warrant-derived evidence harness generator (VER04h / VER-P030)
//!
//! Turns a checked Warrant document into one Rust test target (to be run with
//! `harness = false` on `coding_adventures_test_bootstrap`) containing, for
//! every `example` and every `claim`:
//!
//! * the example as an L0 case,
//! * a bounded-exhaustive suite over a finite domain,
//! * an L2 property suite with relation-biased generators,
//! * a coverage-guided fuzz suite,
//! * negative controls (the same suites re-run with an injected adapter fault
//!   must fail),
//!
//! and writes an evidence manifest when the target runs.
//!
//! ## The oracle is the claim
//!
//! Earlier generators hard-coded `a == b` as the expected value.  Here the
//! claim body and the `model` functions are *compiled*: every supported
//! expression form is translated to Rust over a small dynamic value type `V`
//! (see `evidence_prelude.rs.txt`).  An expression form the translator does not
//! know is a generation error (`W0701`), never a silent skip.
//!
//! ## Determinism
//!
//! The output is a pure function of the checked document, the binding
//! manifest and [`EvidenceOptions`]; the BUILD regeneration check compares the
//! checked-in file with this function's output byte for byte.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use crate::binding::{
    is_rust_identifier, is_rust_path, validate_bindings, validate_host_spec, BindingManifest,
    EvidenceBindingFile, HostShape, HostSpec, HostTy, InoutForm, OpBinding, MAX_EXPORT_SEGMENTS,
};
use crate::checker::{
    CheckedOp, CheckedWarrantModule, DiagnosticCode as CheckerCode, PostSlot, Type as CheckedType,
};
use crate::codegen::{
    classify_claims, find_all_operations_in_expr, find_operation_in_expr, hex_decode, ClaimKind,
    CodegenError, CodegenErrorKind, DiagnosticCode,
};
use crate::driver::{validate_driver_consistency, validate_driver_record_strings, NEEDY_FAULTS};
use crate::fixed::{self, FixedTy};
use crate::parser::{
    refuse_in_lane, valid_table_path, BinaryOp, Declaration, EnsuresDecl, Expression, Lane,
    Literal, OpDecl, Parameter, Pattern, ProjKey, TypeExpr, UnaryOp, Version, WarrantFile, Width,
};
use crate::vectors::{self, LoadedTable, Shape as ColShape};

mod driver_gen;
mod inout;
pub mod state_roles;

/// The runtime prelude embedded verbatim in every generated harness.
const PRELUDE: &str = include_str!("evidence_prelude.rs.txt");

/// Default maximum size of the Cartesian product of binder domains (VER04h
/// section 3).  A package may raise it in [`EvidenceOptions::exhaustive_budget`]
/// when it can justify the wall-clock cost (gf256 does so for `U8^3`, 2^24).
pub const EXHAUSTIVE_BUDGET: u64 = 400_000;

/// Largest fixed width (`Bytes<N>` binder or `op<N>` call width) the generator
/// accepts.  The enumerated domain of `Bytes<N>` holds `4 + 3N` values of `N`
/// bytes each, i.e. about `3N^2` bytes, and every width becomes a monomorphised
/// const-generic arm in the adapter; both must stay small (W0707).
pub const MAX_FIXED_WIDTH: u64 = 4096;

/// Memory budget for all binder domains of one claim, in bytes.  The element
/// budget alone is not enough: `Bytes<100000>` has only ~300k elements but
/// would materialise ~30 GB (VER04h section 3, audit A2).
pub const DOMAIN_BYTES_BUDGET: u64 = 64 * 1024 * 1024;

/// Upper bound on the heap/stack footprint of one `V` value besides its
/// payload bytes.
pub const VALUE_OVERHEAD: u64 = 32;

/// Maximum number of concrete registrations exposed by the checked evidence
/// registration planner. This is intentionally below the report reader's
/// 16-MiB manifest cap even for rows with short identifiers.
pub const MAX_EVIDENCE_REGISTRATION_ROWS: usize = 262_144;

/// Maximum number of operation-reference edges across complete applied-call
/// membership and profile-filtered telemetry membership in one plan.
pub const MAX_EVIDENCE_REGISTRATION_CALL_EDGES: usize = 1_048_576;

/// Maximum deterministic planner work units. One unit is charged for each
/// source-call membership, inverted control membership, union visit, and
/// registration metadata row processed after AST parsing.
pub const MAX_EVIDENCE_REGISTRATION_WORK_UNITS: usize = 4_194_304;

/// Aggregate UTF-8 byte budget for operation names and registration metadata
/// owned by one plan (including all registration identifiers).
pub const MAX_EVIDENCE_REGISTRATION_PLAN_BYTES: usize = 16 * 1024 * 1024;

/// The allocation cap of the WX-H observer, per observed adapter call (VER04j
/// section 6.3: a tool-profile value, 64 MiB by default).  It is echoed into the
/// generated `OBSERVER_CAP_BYTES` constant of a document that has an `output` or
/// `heap` bound, and into no other.
pub const OBSERVER_CAP_BYTES: u64 = 64 * 1024 * 1024;

/// Generation parameters. Every value is echoed into the manifest or the
/// generated constants, so changing one changes the checked-in file.
#[derive(Clone, Debug)]
pub struct EvidenceOptions {
    pub package_crate: String,
    pub spec_path: String,
    pub spec_sha256: String,
    pub seed: u64,
    pub property_cases: u64,
    pub fuzz_iterations: u64,
    pub negctl_fuzz_iterations: u64,
    /// Largest Cartesian product of binder domains one claim may enumerate;
    /// echoed into the generated `EXHAUSTIVE_BUDGET` constant.
    pub exhaustive_budget: u64,
    /// Rust parameter types of each operation's export, by operation name
    /// (`u8`, `u16`, `u32`, `u64`).  Only the scalar adapter consults it; an
    /// absent entry means the Rust type matching the Warrant type (`U8` is
    /// `u8`, `U64` is `u64`, `Nat` is `u32`).
    pub arg_types: BTreeMap<String, Vec<String>>,
    /// WX-A host composites (`struct`/`enum` lines, `ret=`, `errors=`); empty
    /// for a package with no composite operation.
    pub hosts: HostSpec,
}

fn unsupported(msg: impl Into<String>, span: (usize, usize)) -> CodegenError {
    CodegenError {
        code: DiagnosticCode::W0701,
        kind: CodegenErrorKind::UnsupportedTarget(msg.into()),
        span,
    }
}

fn width_too_large(n: u64, span: (usize, usize)) -> CodegenError {
    CodegenError {
        code: DiagnosticCode::W0707,
        kind: CodegenErrorKind::UnsupportedTarget(format!(
            "fixed width {n} exceeds the cap {MAX_FIXED_WIDTH}"
        )),
        span,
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

// ---------------------------------------------------------------------------
// Binder types and domain sizes
// ---------------------------------------------------------------------------

/// The name of the error type of a [`Ty::Res`] (`E` in `Result<T, E>`).
///
/// The generator never needs it (the harness prelude names only the cases), but
/// an evaluator-compatible `Result` error value is keyed on it, so the public
/// domain enumerator ([`crate::domain`]) must know it.  It is *ignored by
/// equality* so that carrying it changes no slot match or type comparison the
/// generator makes: two result types that differ only here still compare equal,
/// exactly as before the field existed.
///
/// **Consequence:** `Domain::Res` values that differ only in error type name
/// compare equal, so `Domain ==` must not be used as a cache key for *values*
/// (two such domains enumerate different error values).
#[derive(Clone, Debug, Eq)]
pub struct ErrName(pub String);

impl PartialEq for ErrName {
    fn eq(&self, _other: &ErrName) -> bool {
        true
    }
}

/// Generator-side binder type (mirrors `Ty` in the prelude).
///
/// The first nine variants are the scalar types of WX-B; the rest are the WX-A
/// composites, built from component types (VER04j section 4.7).
///
/// Equality ignores the error type name inside `Res` (see [`ErrName`]), so `==`
/// is a *type-shape* comparison, not a value-identity one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Ty {
    Bool,
    U8,
    U64,
    Nat,
    Bytes,
    BytesN(u64),
    /// v1: a fixed-width binder at its default domain (full for `U8 I8 U16
    /// I16`, the edge set for the wider types).
    Fx(FixedTy),
    /// v1: a `U16`/`I16` binder demoted to its edge set by the budget rule.
    FxEdge(FixedTy),
    /// v1: a `Nat` that flows directly into a shift count or bit index.
    NatCount,
    /// WX-A: `(T1, ..., Tn)`.
    Tuple(Vec<Ty>),
    /// WX-A: a record (one constructor named like the type) or a variant: the
    /// constructors and their field types, in declaration order.
    Data {
        name: String,
        ctors: Vec<(String, Vec<Ty>)>,
        /// Declared as a `record` (not a `variant`): the evaluator's
        /// `EvalValue::Con.record`.  Read from the declaration.
        record: bool,
    },
    /// WX-A: `Option<T>`.
    Opt(Box<Ty>),
    /// WX-A: `Result<T, E>` with the error cases of `E` in declaration order.
    Res(Box<Ty>, Vec<String>, ErrName),
    /// WX-A: `List<T>`.
    List(Box<Ty>),
    /// WX-F: a `Bytes` binder of a claim calling a driven operation with
    /// `lengths=` hints (VER04k 3.7): the base byte-string domain plus the
    /// `00`/`a5` fills at each hinted length (sorted, deduplicated).
    BytesHinted(Vec<u64>),
    /// WX-F: a `List<Bytes>` binder of a claim calling a driven operation
    /// (VER04k 3.7). Identical to `List<Bytes>` in domain, size and draws;
    /// the mark exists so the property generator's relation bias can
    /// re-chunk pairs of them (same bytes, new split) instead of cloning.
    ListDriven,
}

impl Ty {
    /// The prelude's `Ty` value as Rust source.  Composites borrow `'static`
    /// slices, which constant promotion allows in a `const`.
    fn rust(&self) -> String {
        match self {
            Ty::Fx(f) => format!("Ty::Fx(F::{})", f.name()),
            Ty::FxEdge(f) => format!("Ty::FxEdge(F::{})", f.name()),
            Ty::NatCount => "Ty::NatCount".into(),
            Ty::Bool => "Ty::Bool".into(),
            Ty::U8 => "Ty::U8".into(),
            Ty::U64 => "Ty::U64".into(),
            Ty::Nat => "Ty::Nat".into(),
            Ty::Bytes => "Ty::Bytes".into(),
            Ty::BytesHinted(ls) => {
                let items: Vec<String> = ls.iter().map(|l| l.to_string()).collect();
                format!("Ty::BytesHinted(&[{}])", items.join(", "))
            }
            Ty::BytesN(n) => format!("Ty::BytesN({n})"),
            Ty::Tuple(cs) => {
                let items: Vec<String> = cs.iter().map(Ty::rust).collect();
                format!("Ty::Tuple(&[{}])", items.join(", "))
            }
            Ty::Data { name, ctors, .. } => {
                let items: Vec<String> = ctors
                    .iter()
                    .map(|(c, fs)| {
                        let fields: Vec<String> = fs.iter().map(Ty::rust).collect();
                        format!("(\"{c}\", &[{}])", fields.join(", "))
                    })
                    .collect();
                format!("Ty::Data(\"{name}\", &[{}])", items.join(", "))
            }
            Ty::Opt(t) => format!("Ty::Opt(&{})", t.rust()),
            Ty::Res(t, cases, _) => {
                let items: Vec<String> = cases.iter().map(|c| format!("\"{c}\"")).collect();
                format!("Ty::Res(&{}, &[{}])", t.rust(), items.join(", "))
            }
            Ty::List(t) => format!("Ty::List(&{})", t.rust()),
            Ty::ListDriven => "Ty::ListDriven".into(),
        }
    }

    /// Closed-form size of the domain the prelude enumerates (VER04h section 3
    /// and, for composites, VER04j section 4.7).
    ///
    /// `None` means "does not fit in a `u64`" and callers must treat it as
    /// over budget.  (Arithmetic here is checked on purpose: a wrapped
    /// product of eight `U8` binders is `2^64 = 0`, which used to pass the
    /// budget and send the enumeration into an effectively endless loop.)
    ///
    /// ```text
    /// (U64, Nat)            377 * 65 = 24,505     product, lexicographic
    /// variant A(Bool)|B     2 + 1 = 3             concatenation of products
    /// Option<T>             1 + |T|
    /// Result<T, E>          |T| + #cases
    /// List<T>               1 + d + d^2 + e^3     d = min(16,|T|), e = min(4,|T|)
    /// ```
    pub fn domain_size(&self) -> Option<u64> {
        match self {
            Ty::Bool => Some(2),
            Ty::U8 => Some(256),
            Ty::Nat => Some(65),
            Ty::U64 => Some(256 + 56 + 1 + 64),
            Ty::NatCount => Some(65 + 8),
            Ty::Fx(f) if f.bits() <= 16 => Some(1u64 << f.bits()),
            Ty::Fx(f) | Ty::FxEdge(f) => Some(fixed::edge_domain(*f).len() as u64),
            Ty::Bytes => Some(1 + 256 + 16 + 64 + 10),
            // The base domain plus two fills (`00`/`a5`) per hinted length,
            // exactly what the prelude enumerates.
            Ty::BytesHinted(ls) => 347u64.checked_add((ls.len() as u64).checked_mul(2)?),
            Ty::BytesN(n) if *n > MAX_FIXED_WIDTH => None,
            Ty::BytesN(0) => Some(1),
            Ty::BytesN(1) => Some(256),
            Ty::BytesN(n) if *n <= 3 => 4u64.checked_pow(*n as u32),
            Ty::BytesN(n) => 3u64.checked_mul(*n)?.checked_add(4),
            Ty::Tuple(cs) => product_size(cs),
            Ty::Data { ctors, .. } => {
                let mut total = 0u64;
                for (_, fields) in ctors {
                    total = total.checked_add(product_size(fields)?)?;
                }
                Some(total)
            }
            Ty::Opt(t) => t.domain_size()?.checked_add(1),
            Ty::Res(t, cases, _) => t.domain_size()?.checked_add(cases.len() as u64),
            // Marked binders enumerate exactly like `List<Bytes>`.
            Ty::ListDriven => Ty::List(Box::new(Ty::Bytes)).domain_size(),
            Ty::List(t) => {
                let n = t.domain_size()?;
                let (d, e) = (n.min(16), n.min(4));
                1u64.checked_add(d)?
                    .checked_add(d * d)?
                    .checked_add(e * e * e)
            }
        }
    }

    /// The most bytes one element of the domain can occupy: every node costs
    /// [`VALUE_OVERHEAD`] plus, for `Bytes`, its payload (VER04j section 14.1,
    /// item 20).  For a scalar this is the exact `payload + overhead` of VER04h.
    fn elem_cost(&self) -> Option<u64> {
        let node = VALUE_OVERHEAD;
        match self {
            Ty::Bytes => node.checked_add(8),
            // Upper bound like every other arm: the longest fill (or the
            // base 8-byte payload, whichever is more) plus the node.
            // Mirrored exactly by the prelude's `domain_bytes`.
            Ty::BytesHinted(ls) => {
                let longest = ls.iter().copied().max().unwrap_or(0).max(8);
                node.checked_add(longest)
            }
            Ty::BytesN(n) => node.checked_add(*n),
            Ty::Tuple(cs) => {
                let mut c = node;
                for t in cs {
                    c = c.checked_add(t.elem_cost()?)?;
                }
                Some(c)
            }
            Ty::Data { ctors, .. } => {
                let mut worst = 0u64;
                for (_, fields) in ctors {
                    let mut c = 0u64;
                    for t in fields {
                        c = c.checked_add(t.elem_cost()?)?;
                    }
                    worst = worst.max(c);
                }
                node.checked_add(worst)
            }
            Ty::Opt(t) => node.checked_add(t.elem_cost()?),
            Ty::Res(t, _, _) => node.checked_add(t.elem_cost()?.max(2 * node)),
            Ty::List(t) => node.checked_add(t.elem_cost()?.checked_mul(3)?),
            Ty::ListDriven => Ty::List(Box::new(Ty::Bytes)).elem_cost(),
            _ => Some(node),
        }
    }

    /// Upper bound on the bytes the enumerated domain occupies.
    pub fn domain_bytes(&self) -> Option<u64> {
        self.domain_size()?.checked_mul(self.elem_cost()?)
    }
}

/// Size of the Cartesian product of component domains (`None` on overflow).
pub fn product_size(cs: &[Ty]) -> Option<u64> {
    let mut n = 1u64;
    for c in cs {
        n = n.checked_mul(c.domain_size()?)?;
    }
    Some(n)
}

/// Cartesian-product size and total domain bytes of a binder list, or `None`
/// when either overflows a `u64` or a width is over the cap.
pub fn claim_domain(tys: &[Ty]) -> Option<(u64, u64)> {
    let mut product = 1u64;
    let mut bytes = 0u64;
    for t in tys {
        product = product.checked_mul(t.domain_size()?)?;
        bytes = bytes.checked_add(t.domain_bytes()?)?;
    }
    Some((product, bytes))
}

/// The fields of a record or constructor: name and declared type.
type FieldTys<'a> = Vec<(&'a str, TypeExpr<'a>)>;

/// What the generator needs to know about the document's type declarations to
/// turn a `TypeExpr` into a [`Ty`]: aliases, records, variants, error types
/// and the constructor table.
#[derive(Default)]
pub(crate) struct TyEnv<'a> {
    aliases: HashMap<&'a str, TypeExpr<'a>>,
    records: HashMap<&'a str, FieldTys<'a>>,
    variants: HashMap<&'a str, Vec<(&'a str, FieldTys<'a>)>>,
    errors: HashMap<&'a str, Vec<&'a str>>,
    /// constructor name -> (type name, index, arity)
    ctors: HashMap<String, (String, usize, usize)>,
    /// record type name -> field names in order
    fields: BTreeMap<String, Vec<String>>,
}

impl<'a> TyEnv<'a> {
    pub(crate) fn new(file: &WarrantFile<'a>) -> TyEnv<'a> {
        let mut env = TyEnv {
            aliases: HashMap::new(),
            records: HashMap::new(),
            variants: HashMap::new(),
            errors: HashMap::new(),
            ctors: HashMap::new(),
            fields: BTreeMap::new(),
        };
        for d in &file.declarations {
            match d {
                Declaration::Model(m) if m.body.is_none() => {
                    env.aliases.insert(m.name, m.target_type.clone());
                }
                Declaration::Error(e) => {
                    env.errors.insert(e.name, e.variants.clone());
                }
                Declaration::Record(r) => {
                    env.ctors
                        .insert(r.name.to_string(), (r.name.to_string(), 0, r.fields.len()));
                    env.fields.insert(
                        r.name.to_string(),
                        r.fields.iter().map(|f| f.name.to_string()).collect(),
                    );
                    env.records.insert(
                        r.name,
                        r.fields.iter().map(|f| (f.name, f.ty.clone())).collect(),
                    );
                }
                Declaration::Variant(v) => {
                    let mut list = Vec::new();
                    for (i, c) in v.ctors.iter().enumerate() {
                        env.ctors
                            .insert(c.name.to_string(), (v.name.to_string(), i, c.fields.len()));
                        list.push((
                            c.name,
                            c.fields.iter().map(|f| (f.name, f.ty.clone())).collect(),
                        ));
                    }
                    env.variants.insert(v.name, list);
                }
                _ => {}
            }
        }
        env
    }

    /// Does the declared type mention a composite (tuple, record, variant)?
    fn has_composite(&self, t: &TypeExpr<'_>, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        match t {
            TypeExpr::Tuple { .. } => true,
            TypeExpr::Named { name, .. } => {
                self.records.contains_key(name)
                    || self.variants.contains_key(name)
                    || self
                        .aliases
                        .get(name)
                        .is_some_and(|a| self.has_composite(a, depth + 1))
            }
            TypeExpr::Option { inner, .. } | TypeExpr::List { inner, .. } => {
                self.has_composite(inner, depth + 1)
            }
            TypeExpr::Result { ok_type, .. } => self.has_composite(ok_type, depth + 1),
            TypeExpr::Bytes { .. } | TypeExpr::Bits { .. } => false,
        }
    }
}

/// Resolve a declared type to the generator's [`Ty`] (aliases, records,
/// variants and error types looked up in `env`).  Fixed-width names are `Fx`
/// only in a v1 document.
pub(crate) fn ty_of_type<'a>(
    t: &TypeExpr<'a>,
    env: &TyEnv<'a>,
    v1: bool,
    span: (usize, usize),
    depth: usize,
) -> Result<Ty, CodegenError> {
    let nodes = std::cell::Cell::new(0usize);
    ty_of_type_in(t, env, v1, span, depth, &nodes)
}

/// Does the declared type `t`, resolved the way the generator resolves it, mention the record
/// (or variant) named `target` anywhere inside it?
///
/// The resolution is the generator's own: names are looked up in the [`TyEnv`] that
/// [`ty_of_type`] uses (`model Name = Type` aliases, records, variants), so `model State = Impl`
/// makes `State` mention `Impl`, as do `Option<State>`, `Result<State, E>`, `(State, U8)` and a
/// record with a `State` field.  It exists for gates that must agree with the generator by
/// construction (VOS-039c, CC11) instead of re-reading type text with their own rules.
///
/// Fails closed: a name it cannot resolve, or an alias or record chain nested deeper than 64
/// (the generator's own depth bound), counts as a mention.  A type already expanded adds
/// nothing the first expansion did not, so a shared sub-type is walked once (no diamond blow-up); a cycle is a mention.
pub fn type_mentions(file: &WarrantFile<'_>, t: &TypeExpr<'_>, target: &str) -> bool {
    // A hardware document is outside this lane (VER04w 9.1): the answer is the
    // conservative one, "mentions", so no gate built on it can admit the type.
    if crate::parser::refuse_in_lane(file, crate::parser::Lane::RustEvidence).is_err() {
        return true;
    }
    let env = TyEnv::new(file);
    let mut seen = Seen::default();
    mentions_in(&env, t, target, 0, &mut seen)
}

/// Whether the generated `tuple1-field-flip-last` mutation is eligible for this checked
/// operation's resolved return type. CC11 uses this same predicate when it admits a natural-pair
/// successor, so the component checker cannot promise a fault that the writer will reject.
pub fn tuple1_field_flip_last_eligible(file: &WarrantFile<'_>, op: &OpDecl<'_>) -> bool {
    // Outside the lane (VER04w 9.1): never eligible, so no mutation is promised.
    if crate::parser::refuse_in_lane(file, crate::parser::Lane::RustEvidence).is_err() {
        return false;
    }
    let env = TyEnv::new(file);
    let v1 = file.version == Version::V1;
    ty_of_type(&op.return_type, &env, v1, op.span, 0)
        .is_ok_and(|ty| tuple1_last_numeric_eligible(&ty))
}

fn tuple1_last_numeric_eligible(full: &Ty) -> bool {
    matches!(full, Ty::Tuple(cs)
        if cs.len() == 2
            && matches!(&cs[1], Ty::Data { record: true, ctors, .. }
                if ctors.len() == 1
                    && ctors[0].1.iter().filter(|ty| is_numeric(ty)).count() >= 2))
}

fn mentions_in<'a>(
    env: &TyEnv<'a>,
    t: &TypeExpr<'a>,
    target: &str,
    depth: usize,
    seen: &mut Seen,
) -> bool {
    if depth > 64 {
        return true;
    }
    match t {
        // `Bits<N>` is a scalar: it names no record, variant or error type.
        TypeExpr::Bytes { .. } | TypeExpr::Bits { .. } => false,
        TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => {
            mentions_in(env, inner, target, depth + 1, seen)
        }
        TypeExpr::Tuple { elems, .. } => elems
            .iter()
            .any(|e| mentions_in(env, e, target, depth + 1, seen)),
        TypeExpr::Result {
            ok_type, err_name, ..
        } => *err_name == target || mentions_in(env, ok_type, target, depth + 1, seen),
        TypeExpr::Named { name, .. } => {
            if *name == target {
                return true;
            }
            if matches!(*name, "Bytes" | "Bool" | "U8" | "U64" | "Nat")
                || FixedTy::from_name(name).is_some()
            {
                return false;
            }
            if !(env.aliases.contains_key(name)
                || env.records.contains_key(name)
                || env.variants.contains_key(name))
            {
                return true;
            }
            // A name met again while its own expansion is still open is a cycle (the checker
            // refuses an alias cycle, W0203): fail closed.  A name already fully expanded
            // without a mention adds nothing, so it is not walked twice.
            if seen.done.contains(*name) {
                return false;
            }
            if !seen.open.insert((*name).to_string()) {
                return true;
            }
            let found = if let Some(a) = env.aliases.get(name) {
                mentions_in(env, a, target, depth + 1, seen)
            } else if let Some(fs) = env.records.get(name) {
                fs.iter()
                    .any(|(_, ft)| mentions_in(env, ft, target, depth + 1, seen))
            } else {
                env.variants.get(name).is_some_and(|cs| {
                    cs.iter().any(|(_, fs)| {
                        fs.iter()
                            .any(|(_, ft)| mentions_in(env, ft, target, depth + 1, seen))
                    })
                })
            };
            seen.open.remove(*name);
            seen.done.insert((*name).to_string());
            found
        }
    }
}

/// The names [`type_mentions`] has expanded: `open` are on the current path, `done` are finished.
#[derive(Default)]
struct Seen {
    open: HashSet<String>,
    done: HashSet<String>,
}

/// Most nodes a binder or result type may expand to.  Records and variants are
/// inlined by value, so a diamond (`Li(a: L(i-1), b: L(i-1))`) is exponential in
/// its depth although it is a few lines of source; the cap refuses it before any
/// size computation walks the expanded tree (W0706).
pub const MAX_TYPE_NODES: usize = 4096;

fn ty_of_type_in<'a>(
    t: &TypeExpr<'a>,
    env: &TyEnv<'a>,
    v1: bool,
    span: (usize, usize),
    depth: usize,
    nodes: &std::cell::Cell<usize>,
) -> Result<Ty, CodegenError> {
    if depth > 64 {
        return Err(unsupported("type nests too deeply or is recursive", span));
    }
    nodes.set(nodes.get() + 1);
    if nodes.get() > MAX_TYPE_NODES {
        return Err(CodegenError {
            code: DiagnosticCode::W0706,
            kind: CodegenErrorKind::UnsupportedTarget(format!(
                "type expands to more than {MAX_TYPE_NODES} nodes"
            )),
            span,
        });
    }
    let rec = |t: &TypeExpr<'a>| ty_of_type_in(t, env, v1, span, depth + 1, nodes);
    match t {
        TypeExpr::Bytes { width: None, .. } => Ok(Ty::Bytes),
        TypeExpr::Bytes {
            width: Some(Width::Literal(n)),
            ..
        } => {
            if *n > MAX_FIXED_WIDTH {
                return Err(width_too_large(*n, span));
            }
            Ok(Ty::BytesN(*n))
        }
        TypeExpr::Bytes { .. } => Err(unsupported("a symbolic width in a binder type", span)),
        // A hardware document never reaches the evidence generator (its entries
        // refuse it with W0809); a hand-built AST that carries `Bits` is refused here
        // by name, as the lane rule of VER04w section 10 wants.
        TypeExpr::Bits { .. } => Err(unsupported("a Bits type (the hardware profile)", span)),
        TypeExpr::Named { name, .. } => {
            if v1 {
                if let Some(f) = FixedTy::from_name(name) {
                    return Ok(Ty::Fx(f));
                }
            }
            match *name {
                "Bytes" => Ok(Ty::Bytes),
                "Bool" => Ok(Ty::Bool),
                "U8" => Ok(Ty::U8),
                "U64" => Ok(Ty::U64),
                "Nat" => Ok(Ty::Nat),
                other if v1 => {
                    if let Some(a) = env.aliases.get(other) {
                        return rec(a);
                    }
                    if let Some(fields) = env.records.get(other) {
                        let fs: Result<Vec<Ty>, _> = fields.iter().map(|(_, t)| rec(t)).collect();
                        return Ok(Ty::Data {
                            name: other.to_string(),
                            ctors: vec![(other.to_string(), fs?)],
                            record: true,
                        });
                    }
                    if let Some(ctors) = env.variants.get(other) {
                        let mut out = Vec::new();
                        for (c, fields) in ctors {
                            let fs: Result<Vec<Ty>, _> =
                                fields.iter().map(|(_, t)| rec(t)).collect();
                            out.push((c.to_string(), fs?));
                        }
                        return Ok(Ty::Data {
                            name: other.to_string(),
                            ctors: out,
                            record: false,
                        });
                    }
                    Err(unsupported(format!("binder type {other}"), span))
                }
                other => Err(unsupported(format!("binder type {other}"), span)),
            }
        }
        _ if !v1 => Err(unsupported(
            "a binder type the generator cannot enumerate",
            span,
        )),
        TypeExpr::Tuple { elems, .. } => {
            let cs: Result<Vec<Ty>, _> = elems.iter().map(rec).collect();
            Ok(Ty::Tuple(cs?))
        }
        TypeExpr::Option { inner, .. } => Ok(Ty::Opt(Box::new(rec(inner)?))),
        TypeExpr::List { inner, .. } => Ok(Ty::List(Box::new(rec(inner)?))),
        TypeExpr::Result {
            ok_type, err_name, ..
        } => {
            let cases = env
                .errors
                .get(err_name)
                .ok_or_else(|| unsupported(format!("error type {err_name}"), span))?;
            Ok(Ty::Res(
                Box::new(rec(ok_type)?),
                cases.iter().map(|c| c.to_string()).collect(),
                ErrName(err_name.to_string()),
            ))
        }
    }
}

fn ty_of<'a>(p: &Parameter<'a>, v1: bool, env: &TyEnv<'a>) -> Result<Ty, CodegenError> {
    ty_of_type(&p.param_type, env, v1, p.span, 0).map_err(|e| {
        if e.code == DiagnosticCode::W0701
            && matches!(&e.kind, CodegenErrorKind::UnsupportedTarget(m)
                if m.starts_with("a binder type the generator cannot enumerate"))
        {
            unsupported(
                format!(
                    "binder `{}` has a type the generator cannot enumerate",
                    p.name
                ),
                p.span,
            )
        } else {
            e
        }
    })
}

// ---------------------------------------------------------------------------
// Expression translation
// ---------------------------------------------------------------------------

struct Cx<'c> {
    binders: HashSet<String>,
    models: &'c HashSet<String>,
    ops: &'c HashMap<String, usize>,
    errors: &'c HashSet<String>,
    allow_ops: bool,
    widths: &'c mut BTreeMap<String, BTreeSet<u64>>,
    /// The document is a v1 document (WX-B/WX-C built-ins and types).
    v1: bool,
    /// WX-A constructors: name -> (type name, index, arity).
    ctors: &'c HashMap<String, (String, usize, usize)>,
    /// Instrument operation returns only in D202b's eligible ordinary-example
    /// helpers. Excluded/legacy profiles and non-example expressions keep the
    /// old bytes; eligible public example semantics and calls stay unchanged.
    example_call_tracking: Option<String>,
    /// Instrument adapter returns only in D202b's eligible ordinary subject
    /// claim evaluator. Public/legacy claim paths keep their existing API.
    claim_call_tracking: Option<String>,
    /// The document builds sequences: every expression node is charged to a
    /// `Meter` named `mt`, as the ground evaluator charges it (VER04k 2.7).
    metered: bool,
}

/// Translate the expression of one evaluation (an example, a claim body, one
/// refinement, ...).  In a metered document the evaluation gets its own meter.
fn emit(e: &Expression<'_>, cx: &mut Cx<'_>) -> Result<String, CodegenError> {
    let code = emit_node(e, cx)?;
    Ok(if cx.metered {
        format!("Meter::run(|mt| {code})")
    } else {
        code
    })
}

/// Translate one node inside an evaluation: under the meter `mt` it costs one
/// work unit and one depth level.
fn emit_node(e: &Expression<'_>, cx: &mut Cx<'_>) -> Result<String, CodegenError> {
    let code = emit_form(e, cx)?;
    Ok(if cx.metered {
        format!("mt.node(|| {code})")
    } else {
        code
    })
}

fn emit_form(e: &Expression<'_>, cx: &mut Cx<'_>) -> Result<String, CodegenError> {
    let sp = span_of(e);
    // The charges beyond the node's own are added only under the meter, so an
    // unmetered document's text is unchanged.
    let metered = cx.metered;
    let charged = |method: &str, code: String| {
        if metered {
            format!("mt.{method}({code})")
        } else {
            code
        }
    };
    Ok(match e {
        // A group is a node of its own (VER04k 2.7, S0 E3).
        Expression::Grouped { inner, .. } => emit_node(inner, cx)?,
        Expression::Literal { lit, .. } => match lit {
            Literal::Bool(b) => format!("V::Bool({b})"),
            Literal::U64(n) if cx.v1 => format!("V::Fixed(F::U64, {n}i128)"),
            Literal::U8(n) if cx.v1 => format!("V::Fixed(F::U8, {n}i128)"),
            Literal::Int(n) if cx.v1 => format!("V::Int({n}i128)"),
            Literal::Fixed(f, v) => format!("V::Fixed(F::{}, {v}i128)", f.name()),
            Literal::U64(n) => format!("V::U64({n}u64)"),
            Literal::U8(n) => format!("V::Nat({n}u64)"),
            Literal::Int(n) => format!("V::Nat({n}u64)"),
            Literal::Bytes(hex) => {
                let bytes = hex_decode(hex, sp)?;
                if bytes.is_empty() {
                    "V::Bytes(Vec::new())".into()
                } else {
                    let items: Vec<String> = bytes.iter().map(|b| format!("0x{b:02x}")).collect();
                    charged("build", format!("V::Bytes(vec![{}])", items.join(", ")))
                }
            }
        },
        Expression::Unary { op, operand, .. } => match op {
            UnaryOp::Not => format!("V::Bool(!{}.truthy())", emit_node(operand, cx)?),
            UnaryOp::Neg if cx.v1 => format!("V::neg(&{})", emit_node(operand, cx)?),
            UnaryOp::Neg => return Err(unsupported("unary minus", sp)),
        },
        Expression::Binary {
            op, left, right, ..
        } => {
            let l = emit_node(left, cx)?;
            let r = emit_node(right, cx)?;
            match op {
                BinaryOp::Eq => format!("V::Bool({l} == {r})"),
                BinaryOp::NotEq => format!("V::Bool({l} != {r})"),
                BinaryOp::Lt => format!("V::compare(&{l}, &{r}, \"<\")"),
                BinaryOp::Gt => format!("V::compare(&{l}, &{r}, \">\")"),
                BinaryOp::Le => format!("V::compare(&{l}, &{r}, \"<=\")"),
                BinaryOp::Ge => format!("V::compare(&{l}, &{r}, \">=\")"),
                BinaryOp::Add => format!("V::arith(&{l}, &{r}, '+')"),
                BinaryOp::Sub => format!("V::arith(&{l}, &{r}, '-')"),
                BinaryOp::Mul => format!("V::arith(&{l}, &{r}, '*')"),
                BinaryOp::And => format!("V::Bool({l}.truthy() && {r}.truthy())"),
                BinaryOp::Or => format!("V::Bool({l}.truthy() || {r}.truthy())"),
                BinaryOp::Implies => format!("V::Bool(!{l}.truthy() || {r}.truthy())"),
            }
        }
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => format!(
            "(if {}.truthy() {{ {} }} else {{ {} }})",
            emit_node(condition, cx)?,
            emit_node(then_branch, cx)?,
            emit_node(else_branch, cx)?
        ),
        Expression::Reference {
            name, widths, args, ..
        } => {
            let segs = &name.segments;
            // WX-A: `x.f.g` with a binder head is projection and wins over an
            // error constructor of the same spelling (VER04j section 4.3).
            if cx.v1 && segs.len() >= 2 && args.is_none() && cx.binders.contains(segs[0]) {
                let mut out = format!("b_{}", segs[0]);
                if cx.metered {
                    out = format!("mt.copy(&{out})");
                }
                for f in &segs[1..] {
                    if cx.metered {
                        out = format!(
                            "{{ let base = {out}; mt.project(|| base.field_ref(\"{f}\")) }}"
                        );
                    } else {
                        let _ = write!(out, ".field(\"{f}\")");
                    }
                }
                return Ok(out);
            }
            // WX-A constructors: `C(e1, ..., en)` and the bare nullary `C`.
            if segs.len() == 1 && !cx.binders.contains(segs[0]) {
                if let Some((ty, idx, arity)) = cx.ctors.get(segs[0]) {
                    let mut parts = Vec::new();
                    for a in args.iter().flat_map(|l| l.iter()) {
                        parts.push(emit_node(a, cx)?);
                    }
                    if parts.len() != *arity || !widths.is_empty() {
                        return Err(unsupported(
                            format!("constructor `{}` expects {arity} arguments", segs[0]),
                            sp,
                        ));
                    }
                    return Ok(charged(
                        "composite",
                        format!(
                            "V::Con(\"{ty}\", {idx}, \"{}\", vec![{}])",
                            segs[0],
                            parts.join(", ")
                        ),
                    ));
                }
            }
            if segs.len() == 2 && cx.errors.contains(segs[0]) && args.is_none() {
                return Ok(charged("build", format!("V::Name(\"{}\".into())", segs[1])));
            }
            if segs.len() != 1 {
                return Err(unsupported(format!("reference {}", segs.join(".")), sp));
            }
            let n = segs[0];
            match args {
                None => {
                    if cx.binders.contains(n) {
                        if cx.metered {
                            format!("mt.copy(&b_{n})")
                        } else {
                            format!("b_{n}.clone()")
                        }
                    } else if cx.v1 && n == "None" {
                        "V::Opt(None)".to_string()
                    } else {
                        return Err(unsupported(format!("unbound name `{n}`"), sp));
                    }
                }
                Some(list) => {
                    let mut parts = Vec::new();
                    for a in list {
                        parts.push(emit_node(a, cx)?);
                    }
                    let builtin = !cx.models.contains(n) && !cx.ops.contains_key(n);
                    let v1_call = if cx.v1 && builtin {
                        if cx.metered {
                            emit_metered_v1_call(n, widths, &parts, sp)?
                        } else {
                            emit_v1_call(n, widths, &parts, sp)?
                        }
                    } else {
                        None
                    };
                    match n {
                        _ if v1_call.is_some() => v1_call.unwrap(),
                        "Ok" if parts.len() == 1 => {
                            charged("build", format!("V::Ok(Box::new({}))", parts[0]))
                        }
                        "Err" if parts.len() == 1 => {
                            charged("build", format!("V::err_of({})", parts[0]))
                        }
                        "len" if parts.len() == 1 => format!("{}.length()", parts[0]),
                        // WX-H: byte-string `concat`, so a claim can build a
                        // well-formed stream for the operation under test.
                        "concat" if cx.v1 && parts.len() == 2 => {
                            if cx.metered {
                                format!(
                                    "{{ let w0 = {}; let w1 = {}; mt.concat(&w0, &w1); V::concat(&w0, &w1) }}",
                                    parts[0], parts[1]
                                )
                            } else {
                                format!("V::concat(&{}, &{})", parts[0], parts[1])
                            }
                        }
                        _ if cx.models.contains(n) => {
                            let mut args = parts.clone();
                            if cx.metered {
                                args.insert(0, "mt".to_string());
                            }
                            format!("model_{n}({})", args.join(", "))
                        }
                        _ if cx.ops.contains_key(n) => {
                            if !cx.allow_ops {
                                return Err(unsupported(
                                    "operation call inside a model or binder refinement (an admission predicate may use models only, so a fault cannot change which cases are admitted)",
                                    sp,
                                ));
                            }
                            let mut ws = Vec::new();
                            for w in widths {
                                match w {
                                    Width::Literal(v) => {
                                        if *v > MAX_FIXED_WIDTH {
                                            return Err(width_too_large(*v, sp));
                                        }
                                        ws.push(format!("{v}u64"));
                                        cx.widths.entry(n.to_string()).or_default().insert(*v);
                                    }
                                    Width::Named(_) => {
                                        return Err(unsupported("symbolic width in a call", sp));
                                    }
                                }
                            }
                            let call = format!(
                                "op_{n}(&[{}], &[{}], fault)",
                                ws.join(", "),
                                parts.join(", ")
                            );
                            if let Some(example_name) = &cx.example_call_tracking {
                                format!(
                                    "V::__warrant_d202_example_after_adapter_{example_name}(\"{n}\", __warrant_d202_example_target_op, __warrant_d202_example_completed, {call})"
                                )
                            } else if let Some(claim_name) = &cx.claim_call_tracking {
                                format!(
                                    "V::__warrant_d202_claim_after_adapter_{claim_name}(\"{n}\", __warrant_d202_claim_target_op, &__warrant_d202_claim_completed, {call})"
                                )
                            } else {
                                call
                            }
                        }
                        _ => return Err(unsupported(format!("call to `{n}`"), sp)),
                    }
                }
            }
        }
        Expression::Tuple { elements, .. } => {
            let mut parts = Vec::new();
            for el in elements {
                parts.push(emit_node(el, cx)?);
            }
            charged("composite", format!("V::Tup(vec![{}])", parts.join(", ")))
        }
        Expression::Project { base, key, .. } => {
            let b = emit_node(base, cx)?;
            let (get, arg) = match key {
                ProjKey::Index(i) => ("proj", i.to_string()),
                ProjKey::Field(f) => ("field", format!("\"{f}\"")),
            };
            if cx.metered {
                format!("{{ let base = {b}; mt.project(|| base.{get}_ref({arg})) }}")
            } else {
                format!("{b}.{get}({arg})")
            }
        }
        // WX-A `match`: a closure tries each arm's pattern in order; the checker
        // has proved one matches (VER04j sections 4.3 and 4.5).
        Expression::Match { target, arms, .. } => {
            let mut out = format!("(|| -> V {{\nlet s = {};\n", emit_node(target, cx)?);
            for arm in arms {
                let mut names = Vec::new();
                let pat = emit_pattern(&arm.pattern, cx, &mut names, sp)?;
                let added: Vec<String> = names
                    .iter()
                    .filter(|n| cx.binders.insert((*n).clone()))
                    .cloned()
                    .collect();
                let body = emit_node(&arm.body, cx)?;
                for n in &added {
                    cx.binders.remove(n);
                }
                let mut lets = String::new();
                if !names.is_empty() {
                    lets.push_str("let mut it = bs.into_iter(); ");
                    for n in &names {
                        let _ = write!(lets, "let b_{n} = it.next().expect(\"binder\"); ");
                    }
                }
                // The arm's scope copies the values already bound, then adds
                // the pattern's.
                let (matcher, scope) = if cx.metered {
                    let mut bound: Vec<String> =
                        cx.binders.iter().map(|b| format!("&b_{b}")).collect();
                    bound.sort();
                    (
                        "mt.pat_match",
                        format!("mt.copy_env(&[{}]); ", bound.join(", ")),
                    )
                } else {
                    ("pat_match", String::new())
                };
                let _ = writeln!(
                    out,
                    "{{ let mut bs: Vec<V> = Vec::new(); if {matcher}(&{pat}, &s, &mut bs) {{ {scope}{lets}return {body}; }} }}"
                );
            }
            out.push_str("panic!(\"non-exhaustive match\")\n})()");
            out
        }
        // WX-F (VER04k 3.2 item 1): list values in evidence bodies, so a
        // claim can build the driven sequence (`digest_chunks([a, b])`).
        // v1 only: v0 harnesses have no `V::List` (frozen), so v0 keeps
        // the old refusal.
        Expression::List { elements, .. } => {
            if !cx.v1 {
                return Err(unsupported("list inside a v0 body", sp));
            }
            let mut parts = Vec::new();
            for el in elements {
                parts.push(emit_node(el, cx)?);
            }
            let list = format!("V::List(vec![{}])", parts.join(", "));
            if cx.metered {
                format!("{{ mt.list_len({}); mt.composite({list}) }}", parts.len())
            } else {
                list
            }
        }
        Expression::Quantified { .. } => {
            return Err(unsupported("quantifier inside a body", sp));
        }
    })
}

/// A pattern as a prelude `Pat` value expression; binder names are appended to
/// `names` in the order `pat_match` pushes their values (left to right).  A bare
/// NAME that is a declared constructor is a constructor pattern, any other NAME
/// a binder (VER04j section 4.3).
fn emit_pattern(
    p: &Pattern<'_>,
    cx: &Cx<'_>,
    names: &mut Vec<String>,
    span: (usize, usize),
) -> Result<String, CodegenError> {
    Ok(match p {
        Pattern::Wild => "Pat::Wild".into(),
        Pattern::Bool(b) => format!("Pat::Bool({b})"),
        Pattern::None => "Pat::None".into(),
        Pattern::Some(q) => format!("Pat::Some(&{})", emit_pattern(q, cx, names, span)?),
        Pattern::Ok(q) => format!("Pat::Ok(&{})", emit_pattern(q, cx, names, span)?),
        Pattern::Err(q) => format!("Pat::Err(&{})", emit_pattern(q, cx, names, span)?),
        Pattern::Tuple(ps) => {
            let mut items = Vec::new();
            for q in ps {
                items.push(emit_pattern(q, cx, names, span)?);
            }
            format!("Pat::Tup(&[{}])", items.join(", "))
        }
        Pattern::Ctor { name, args } => {
            let segs = &name.segments;
            if segs.len() == 2 {
                return Ok(format!("Pat::Case(\"{}\")", segs[1]));
            }
            if let Some((_, idx, arity)) = cx.ctors.get(segs[0]) {
                if args.len() != *arity {
                    return Err(unsupported(
                        format!("pattern `{}` has the wrong number of fields", segs[0]),
                        span,
                    ));
                }
                let mut items = Vec::new();
                for q in args {
                    items.push(emit_pattern(q, cx, names, span)?);
                }
                return Ok(format!("Pat::Con({idx}, &[{}])", items.join(", ")));
            }
            if !args.is_empty() {
                return Err(unsupported(
                    format!("unknown constructor `{}`", segs[0]),
                    span,
                ));
            }
            names.push(segs[0].to_string());
            "Pat::Bind".into()
        }
    })
}

// ---------------------------------------------------------------------------
// WX-B / WX-C expression translation (v1 documents only)
// ---------------------------------------------------------------------------

/// The static type argument of `widen<T>(x)` and friends, as the prelude's
/// `F::T` constant.
fn static_fixed(widths: &[Width<'_>], span: (usize, usize)) -> Result<String, CodegenError> {
    match widths {
        [Width::Named(n)] if FixedTy::from_name(n).is_some() => Ok(format!("F::{n}")),
        _ => Err(unsupported(
            "static argument is not a fixed-width type",
            span,
        )),
    }
}

/// Translate a call to a v1 built-in over already translated operands, or
/// `None` when `name` is not one (a user model or operation).
fn emit_v1_call(
    name: &str,
    widths: &[Width<'_>],
    p: &[String],
    span: (usize, usize),
) -> Result<Option<String>, CodegenError> {
    let arity = match name {
        "max_value" | "min_value" => 0,
        "widen" | "wrap" | "try" | "to_int" | "to_nat" | "bit_not" | "popcount" | "clz" | "ctz"
        | "be_bytes" | "le_bytes" | "from_be" | "from_le" | "Some" | "fixed" | "to_bytes" => 1,
        "checked_add" | "checked_sub" | "checked_mul" | "div" | "rem" | "div_trunc"
        | "rem_trunc" | "unwrap_or" | "imin" | "imax" | "bit_and" | "bit_or" | "bit_xor"
        | "shl" | "shr" | "sar" | "rotl" | "rotr" | "bit" | "take" | "drop" | "replicate" => 2,
        "slice" => 3,
        _ => return Ok(None),
    };
    if p.len() != arity {
        return Err(unsupported(
            format!("`{name}` expects {arity} operands"),
            span,
        ));
    }
    let t = || static_fixed(widths, span);
    Ok(Some(match name {
        "Some" => format!("V::Opt(Some(Box::new({})))", p[0]),
        // VOS-D025: `fixed<N>(bytes)` is `Some(bytes)` of exactly N bytes, else `None`
        // (the ground evaluator's rule; VER04 section 4).  N is a literal width: a
        // symbolic one has no value in a generated model.
        "fixed" => match widths {
            [Width::Literal(n)] if *n <= MAX_FIXED_WIDTH => {
                format!("V::fixed_n({n}usize, &{})", p[0])
            }
            [Width::Literal(n)] => return Err(width_too_large(*n, span)),
            _ => return Err(unsupported("`fixed` needs one literal width", span)),
        },
        "max_value" => format!("V::max_value({})", t()?),
        "min_value" => format!("V::min_value({})", t()?),
        "widen" => format!("V::widen({}, &{})", t()?, p[0]),
        "wrap" => format!("V::wrap({}, &{})", t()?, p[0]),
        "try" => format!("V::try_({}, &{})", t()?, p[0]),
        "to_int" => format!("V::to_int(&{})", p[0]),
        "to_nat" => format!("V::to_nat(&{})", p[0]),
        "checked_add" => format!("V::checked('+', &{}, &{})", p[0], p[1]),
        "checked_sub" => format!("V::checked('-', &{}, &{})", p[0], p[1]),
        "checked_mul" => format!("V::checked('*', &{}, &{})", p[0], p[1]),
        "div" => format!("V::divrem(true, &{}, &{})", p[0], p[1]),
        "rem" => format!("V::divrem(false, &{}, &{})", p[0], p[1]),
        "div_trunc" => format!("V::divrem_trunc(true, &{}, &{})", p[0], p[1]),
        "rem_trunc" => format!("V::divrem_trunc(false, &{}, &{})", p[0], p[1]),
        "unwrap_or" => format!("V::unwrap_or(&{}, &{})", p[0], p[1]),
        "imin" => format!("V::imin(&{}, &{})", p[0], p[1]),
        "imax" => format!("V::imax(&{}, &{})", p[0], p[1]),
        "bit_and" => format!("V::bitop('&', &{}, &{})", p[0], p[1]),
        "bit_or" => format!("V::bitop('|', &{}, &{})", p[0], p[1]),
        "bit_xor" => format!("V::bitop('^', &{}, &{})", p[0], p[1]),
        "bit_not" => format!("V::bit_not(&{})", p[0]),
        "shl" | "shr" | "sar" | "rotl" | "rotr" => {
            format!("V::shift(\"{name}\", &{}, &{})", p[0], p[1])
        }
        "popcount" | "clz" | "ctz" => format!("V::bitcount(\"{name}\", &{})", p[0]),
        "bit" => format!("V::bit(&{}, &{})", p[0], p[1]),
        "be_bytes" => format!("V::endian_bytes(true, &{})", p[0]),
        "le_bytes" => format!("V::endian_bytes(false, &{})", p[0]),
        // WX-D1 (VER04k 2.2) for evidence bodies: the pilot's split claims, and
        // the two builders a hostile-input model needs to state a limit value.
        // `range`/`to_list` stay refused here until a document needs them (the
        // ground evaluator already has them).
        "take" => format!("V::seq_take(&{}, &{})", p[0], p[1]),
        "drop" => format!("V::seq_drop(&{}, &{})", p[0], p[1]),
        "slice" => format!("V::seq_slice(&{}, &{}, &{})", p[0], p[1], p[2]),
        "replicate" => format!("V::seq_replicate(&{}, &{})", p[0], p[1]),
        "to_bytes" => format!("V::seq_to_bytes(&{})", p[0]),
        "from_be" => format!("V::from_endian(true, {}, &{})", t()?, p[0]),
        _ => format!("V::from_endian(false, {}, &{})", t()?, p[0]),
    }))
}

/// What a metered harness must know about names, which its values do not all
/// carry: an error value keeps only its case, and a value does not say whether
/// its constructor is a record.  Both are the ground evaluator's charges.
fn meter_name_tables(env: &TyEnv<'_>) -> String {
    let mut cases: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, list) in &env.errors {
        for case in list {
            let len = cases.entry(case).or_insert(0);
            // Two errors sharing a case name: charge the longer, so the meter
            // is never below the ground evaluator's.
            *len = (*len).max(name.len());
        }
    }
    let mut out = String::from(
        "#[allow(unused_variables)]\nfn err_ty_len(case: &str) -> u64 {\n    match case {\n",
    );
    for (case, len) in cases {
        let _ = writeln!(out, "        \"{case}\" => {len},");
    }
    // A host's unknown case: the identifier cap, the most a name can cost.
    out.push_str("        _ => 128,\n    }\n}\n\n");
    let records: Vec<String> = env.fields.keys().map(|t| format!("\"{t}\"")).collect();
    let _ = write!(
        out,
        "#[allow(unused_variables)]\nfn is_record(ty: &str) -> bool {{\n    let records: &[&str] = &[{}];\n    records.contains(&ty)\n}}\n\n",
        records.join(", ")
    );
    out
}

/// `emit_v1_call` under the meter.  The operands are bound first, because the
/// sequence forms charge from their values before anything is allocated.
fn emit_metered_v1_call(
    name: &str,
    widths: &[Width<'_>],
    p: &[String],
    span: (usize, usize),
) -> Result<Option<String>, CodegenError> {
    let names: Vec<String> = (0..p.len()).map(|i| format!("w{i}")).collect();
    let Some(call) = emit_v1_call(name, widths, &names, span)? else {
        return Ok(None);
    };
    let binds: String = names
        .iter()
        .zip(p)
        .map(|(n, code)| format!("let {n} = {code}; "))
        .collect();
    let refs: Vec<String> = names.iter().map(|n| format!("&{n}")).collect();
    let method = if name == "drop" { "drop_" } else { name };
    Ok(Some(match name {
        "take" | "drop" | "slice" | "replicate" | "to_bytes" => {
            format!("{{ {binds}mt.{method}({}); {call} }}", refs.join(", "))
        }
        // Passes a value through: a copy, no new data.  The branch is chosen
        // by reference, so nothing is cloned before the copy is admitted.
        "unwrap_or" => format!("{{ {binds}mt.copy(V::unwrap_or_ref(&w0, &w1)) }}"),
        // A `Some` answer copies its operand, then owns the data.
        "fixed" => match widths {
            [Width::Literal(n)] => {
                format!("{{ {binds}mt.fixed(&w0, {n}usize); mt.build({call}) }}")
            }
            _ => return Err(unsupported("`fixed` needs one literal width", span)),
        },
        "shl" | "shr" | "sar" | "rotl" | "rotr" | "popcount" => {
            format!("{{ {binds}mt.shift_work(&w0); mt.build({call}) }}")
        }
        _ => format!("{{ {binds}mt.build({call}) }}"),
    }))
}

/// Names of binders that flow *directly* as the count (second) argument of a
/// shift, rotate or `bit` call (VER04j section 3.6): those `Nat` binders get
/// the count-aware domain.
fn count_binders(e: &Expression<'_>, out: &mut HashSet<String>) {
    match e {
        Expression::Reference { name, args, .. } => {
            if let Some(list) = args {
                if name.segments.len() == 1
                    && matches!(
                        name.segments[0],
                        "shl" | "shr" | "sar" | "rotl" | "rotr" | "bit"
                    )
                {
                    // Parentheses do not matter (VER04r 5.1, 16.10 R10): `shl(x, (n))` selects `n`
                    // exactly as `shl(x, n)` does, because the corpus IR has no groups.
                    let mut count = list.get(1);
                    while let Some(Expression::Grouped { inner, .. }) = count {
                        count = Some(&**inner);
                    }
                    if let Some(Expression::Reference {
                        name: n,
                        args: None,
                        ..
                    }) = count
                    {
                        if n.segments.len() == 1 {
                            out.insert(n.segments[0].to_string());
                        }
                    }
                }
                for a in list {
                    count_binders(a, out);
                }
            }
        }
        Expression::Binary { left, right, .. } => {
            count_binders(left, out);
            count_binders(right, out);
        }
        Expression::Unary { operand, .. } => count_binders(operand, out),
        Expression::Grouped { inner, .. } => count_binders(inner, out),
        Expression::Project { base, .. } => count_binders(base, out),
        Expression::Tuple { elements, .. } => {
            for x in elements {
                count_binders(x, out);
            }
        }
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            count_binders(condition, out);
            count_binders(then_branch, out);
            count_binders(else_branch, out);
        }
        Expression::Quantified { body, .. } => count_binders(body, out),
        Expression::Match { target, arms, .. } => {
            count_binders(target, out);
            for a in arms {
                count_binders(&a.body, out);
            }
        }
        Expression::List { elements, .. } => {
            for x in elements {
                count_binders(x, out);
            }
        }
        Expression::Literal { .. } => {}
    }
}

/// Demote the leftmost full `U16`/`I16` leaf of `ty` (depth first) to its edge
/// set, recording its component path: a tuple component or record field index,
/// and for a variant the constructor name before the field index (`a.Q.0`).
fn demote_first(ty: &mut Ty, path: &mut Vec<String>) -> bool {
    match ty {
        Ty::Fx(f) if f.bits() == 16 => {
            *ty = Ty::FxEdge(*f);
            true
        }
        Ty::Tuple(cs) => cs.iter_mut().enumerate().any(|(i, c)| {
            path.push(i.to_string());
            let hit = demote_first(c, path);
            if !hit {
                path.pop();
            }
            hit
        }),
        Ty::Data { ctors, .. } => {
            let several = ctors.len() > 1;
            ctors.iter_mut().any(|(cname, fs)| {
                if several {
                    path.push(cname.clone());
                }
                let hit = fs.iter_mut().enumerate().any(|(i, c)| {
                    path.push(i.to_string());
                    let hit = demote_first(c, path);
                    if !hit {
                        path.pop();
                    }
                    hit
                });
                if !hit && several {
                    path.pop();
                }
                hit
            })
        }
        Ty::Opt(t) | Ty::List(t) | Ty::Res(t, _, _) => demote_first(t, path),
        _ => false,
    }
}

/// Whether the runtime enumerator covers the declared type's entire value
/// domain. Model lemmas may not inherit the edge or representative samples
/// used by ordinary harness suites. This check recurses through every
/// composite leaf so a full outer constructor set cannot hide sampled fields.
fn lemma_domain_is_complete(ty: &Ty) -> bool {
    match ty {
        Ty::Bool | Ty::U8 => true,
        Ty::Fx(f) => f.bits() <= 16,
        Ty::BytesN(0 | 1) => true,
        Ty::Tuple(fields) => fields.iter().all(lemma_domain_is_complete),
        Ty::Data { ctors, .. } => ctors
            .iter()
            .all(|(_, fields)| fields.iter().all(lemma_domain_is_complete)),
        Ty::Opt(inner) | Ty::Res(inner, _, _) => lemma_domain_is_complete(inner),
        // These runtime domains are explicitly representative/edge sets.
        Ty::FxEdge(_)
        | Ty::U64
        | Ty::Nat
        | Ty::NatCount
        | Ty::Bytes
        | Ty::BytesN(_)
        | Ty::List(_)
        | Ty::BytesHinted(_)
        | Ty::ListDriven => false,
    }
}

/// VER04j section 2.6, the budget rule.  Every binder starts at its default
/// domain (`full` where it has one); while the Cartesian product (or the byte
/// budget) is over `budget`, demote the *leftmost* `full` `U16`/`I16` leaf (for a
/// composite binder, depth first inside it) to its edge set.  Returns the
/// binder index and component path of each demotion, in order.  `U8`/`I8`
/// leaves are never demoted.  If nothing is left to demote and the claim is
/// still over budget the caller reports W0706 -- no silent sampling.
fn demote_for_budget(tys: &mut [Ty], budget: u64) -> Vec<(usize, Vec<String>)> {
    let mut demoted = Vec::new();
    loop {
        let over = match claim_domain(tys) {
            Some((p, b)) => p > budget || b > DOMAIN_BYTES_BUDGET,
            None => true,
        };
        if !over {
            break;
        }
        let mut done = false;
        for (i, t) in tys.iter_mut().enumerate() {
            let mut path = Vec::new();
            if demote_first(t, &mut path) {
                demoted.push((i, path));
                done = true;
                break;
            }
        }
        if !done {
            break;
        }
    }
    demoted
}

/// Budget demotions: binder index and component path, in the order applied.
pub(crate) type Demoted = Vec<(usize, Vec<String>)>;

/// The resolved binder domains of one claim: the declared types, the
/// `NatCount` refinement of a `Nat` that flows into a shift count, and the
/// budget demotion of VER04j section 2.6, then the budget check (`W0706`).
///
/// This is the single definition both the harness generator (in
/// `generate_evidence_harness_with_tables`) and the public
/// [`crate::domain::resolve_binders`] call, so the descriptor *types* (and the
/// demotions) a corpus emitter sees are by construction the generator's.  The
/// *values* are not guaranteed identical: the harness prelude's enumeration
/// order of byte strings differs from the spec's, which changes the first-16 /
/// first-4 prefix a `List` of byte strings takes (see `crate::domain`).  It does
/// no emission and has no side effect.  The returned list names the demotions
/// in the order they were applied (binder index, component path).
pub(crate) fn resolve_claim_tys<'a>(
    binders: &[Parameter<'a>],
    cbody: Option<&Expression<'a>>,
    env: &TyEnv<'a>,
    v1: bool,
    budget: u64,
    label: &str,
    span: (usize, usize),
) -> Result<(Vec<Ty>, Demoted), CodegenError> {
    let mut tys: Vec<Ty> = binders
        .iter()
        .map(|b| ty_of(b, v1, env))
        .collect::<Result<_, _>>()?;
    let mut demoted: Vec<(usize, Vec<String>)> = Vec::new();
    if v1 {
        // A Nat that flows directly into a shift count gets the
        // count-aware domain (VER04j section 3.6).
        let mut counts = HashSet::new();
        if let Some(cbody) = cbody {
            count_binders(cbody, &mut counts);
        }
        for (t, b) in tys.iter_mut().zip(binders.iter()) {
            if *t == Ty::Nat && counts.contains(b.name) {
                *t = Ty::NatCount;
            }
        }
        // The budget rule of section 2.6.
        demoted = demote_for_budget(&mut tys, budget);
    }
    let (shown, over) = match claim_domain(&tys) {
        Some((p, b)) => (
            format!("{p} ({b} bytes)"),
            p > budget || b > DOMAIN_BYTES_BUDGET,
        ),
        None => ("overflowing u64".to_string(), true),
    };
    if over {
        return Err(CodegenError {
            code: DiagnosticCode::W0706,
            kind: CodegenErrorKind::UnsupportedTarget(format!(
                "claim {label} exhaustive domain {shown} exceeds budget {budget} cases / {DOMAIN_BYTES_BUDGET} bytes"
            )),
            span,
        });
    }
    Ok((tys, demoted))
}

// ---------------------------------------------------------------------------
// Fault registry
// ---------------------------------------------------------------------------

/// Every fault a binding may name, in the order the generated `Fault` enum
/// lists the ones a document uses.  The first five are consumed by the
/// fixed-shape (byte-slice / `U64`) adapters; the rest by the scalar adapter
/// (see [`SCALAR_FAULTS`]).  A package's generated enum holds only the faults
/// its bindings reference, so adding a registry entry never changes the output
/// of a package that does not use it.
const FAULTS: &[(&str, &str)] = &[
    ("invert", "Invert"),
    ("ignore-last-byte", "IgnoreLastByte"),
    ("ignore-high-bit", "IgnoreHighBit"),
    ("swap-choice", "SwapChoice"),
    ("missing-error", "MissingError"),
    ("or-for-xor", "OrForXor"),
    ("wrapping-sub", "WrappingSub"),
    ("mul-as-add", "MulAsAdd"),
    ("alt-poly", "AltPoly"),
    ("generator-shift", "GeneratorShift"),
    ("exp-mod-256", "ExpMod256"),
];

/// The faults of VER04j section 4.8: rewrites of a composite operation's result.
/// They apply to the operation they are bound to only.
const WXA_FAULTS: &[(&str, &str)] = &[
    ("drop-consumed", "DropConsumed"),
    ("swap-components", "SwapComponents"),
    ("field-zero", "FieldZero"),
    ("wrong-ctor", "WrongCtor"),
    ("ok-as-err", "OkAsErr"),
    ("off-by-one-consumed", "OffByOneConsumed"),
    // WX-SV2: `field-zero` that is never inert (the lowest bit flips).
    ("field-flip", "FieldFlip"),
    // WX-FAULT2: mutate one directly observable status flag in a record.
    ("bool-field-flip", "BoolFieldFlip"),
    // VOS-D101: flip a byte of the first `Bytes`/`Bytes<N>` field of a
    // record, so an operation whose result is a byte array alone (a
    // state-producing step) can be bound at all.
    ("bytes-field-flip", "BytesFieldFlip"),
    // VOS-039c: `field-flip` aimed at the LAST numeric field, so the oracle
    // register of an `-any` (the last field of `Impl`) can be corrupted.
    ("field-flip-last", "FieldFlipLast"),
    ("tuple0-wrong-ctor", "Tuple0WrongCtor"),
    ("tuple1-wrong-ctor", "Tuple1WrongCtor"),
    ("tuple1-field-zero", "Tuple1FieldZero"),
    ("tuple1-field-flip", "Tuple1FieldFlip"),
    ("tuple1-bool-field-flip", "Tuple1BoolFieldFlip"),
    ("tuple1-field-flip-last", "Tuple1FieldFlipLast"),
    ("record-change", "RecordChange"),
    ("tuple1-record-change", "Tuple1RecordChange"),
    ("drop-state-update", "DropStateUpdate"),
];
const D021_FAULTS: &[&str] = &[
    "tuple0-wrong-ctor",
    "tuple1-wrong-ctor",
    "tuple1-field-zero",
    "tuple1-field-flip",
    "tuple1-bool-field-flip",
    "tuple1-field-flip-last",
    "record-change",
    "tuple1-record-change",
    "drop-state-update",
];

/// Faults for an operation whose result is a byte string (a digest, a codec
/// output): rewrites of the composite adapter's result, so a pinned table (WX-E)
/// has something to fail.  They apply to the operation they are bound to only.
const WXE_FAULTS: &[(&str, &str)] = &[
    ("flip-result-bit", "FlipResultBit"),
    ("drop-last-result-byte", "DropLastResultByte"),
];

/// The faults of VER04j section 6.4 (WX-H), rewrites of a composite adapter's
/// limit parameter or result.  They apply to the operation they are bound to only.
const WXH_FAULTS: &[(&str, &str)] = &[
    ("ignore-limit", "IgnoreLimit"),
    ("off-by-one-limit", "OffByOneLimit"),
    ("limit-after-alloc", "LimitAfterAlloc"),
    ("truncate-silently", "TruncateSilently"),
];

/// The faults of VER04k section 4.8 (WX-G): rewrites of an `inout` adapter's
/// read-back of the post-state.  They apply to the operation they are bound to only.
const WXG_FAULTS: &[(&str, &str)] = &[
    ("stale-post", "StalePost"),
    ("skip-last-write", "SkipLastWrite"),
    ("drop-last-push", "DropLastPush"),
    ("clobber-prefix", "ClobberPrefix"),
    ("cursor-off-by-one", "CursorOffByOne"),
];

/// The faults of VER04k section 3.6 (WX-F): rewrites of a driver adapter's
/// drive plan. They apply to the driven operation they are bound to only.
/// Slice 4 maps the names so bindings validate; the rewrites land in slice 5
/// (no pilot exists yet, so nothing can run them before then).
const WXF_FAULTS: &[(&str, &str)] = &[
    ("drop-last-chunk", "DropLastChunk"),
    ("reorder-chunks", "ReorderChunks"),
    ("duplicate-last-chunk", "DuplicateLastChunk"),
    ("early-finish", "EarlyFinish"),
    ("reset-per-step", "ResetPerStep"),
    ("drop-last-output", "DropLastOutput"),
];

/// VOS-D101 applies to a single-constructor record whose first byte-string
/// field can be flipped: any `Bytes` or `Bytes<N>` field. The fault itself is
/// never inert (see `fault_bytes_field_flip`): an empty array gains a byte.
/// Takes the `Opt`-stripped core, like the `field-flip` arm below.
fn bytes_field_flip_applies(core: &Ty) -> bool {
    matches!(&core, Ty::Data { ctors, .. }
        if ctors.len() == 1 && ctors[0].1.iter().any(|t| matches!(t, Ty::Bytes | Ty::BytesN(_))))
}

/// WX-FAULT2 applies only to a declared record (never a variant) with a
/// directly observable Bool field, optionally behind exactly one Result or
/// Option. Resolve aliases before this predicate is called.
fn bool_field_flip_applies(full: &Ty) -> bool {
    let record_has_bool = |ty: &Ty| {
        matches!(ty, Ty::Data { ctors, record: true, .. }
            if ctors.len() == 1 && ctors[0].1.contains(&Ty::Bool))
    };
    match full {
        Ty::Data { .. } => record_has_bool(full),
        Ty::Res(payload, _, _) | Ty::Opt(payload) => record_has_bool(payload),
        _ => false,
    }
}

pub(crate) fn fault_variant(name: &str) -> Option<&'static str> {
    FAULTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .or_else(|| {
            V1_FAULTS
                .iter()
                .find(|(n, _, _)| *n == name)
                .map(|(_, v, _)| *v)
        })
        .or_else(|| WXA_FAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
        .or_else(|| WXH_FAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
        .or_else(|| WXE_FAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
        .or_else(|| WXG_FAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
        .or_else(|| WXF_FAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
}

/// How a scalar-adapter fault rewrites the call.  Templates are Rust source
/// over `{k}` (the package crate), `{e}` (the export name) and `{args}` (the
/// converted arguments `p0, p1, ...`).
#[derive(Clone, Copy)]
enum ScalarFaultKind {
    /// The call is replaced by the expression.
    Replace(&'static str),
    /// The result `r: u8` is rewritten by the expression.
    Post(&'static str),
    /// The last argument is rewritten by the expression over `p`.
    PreLast(&'static str),
    /// A panic of a fallible operation becomes `Ok(0)` instead of the error.
    MissingError,
}

/// Faults the scalar adapter understands (VER04h section 6, field-arithmetic
/// family).  Each models a mistake a plausible refactor of the real crate
/// could introduce, injected at the adapter so the crate is never modified.
const SCALAR_FAULTS: &[(&str, ScalarFaultKind)] = &[
    // addition done with OR instead of XOR (forgets that 1 + 1 = 0).
    ("or-for-xor", ScalarFaultKind::Replace("p0 | p1")),
    // integer wrapping subtraction instead of XOR.
    (
        "wrapping-sub",
        ScalarFaultKind::Replace("p0.wrapping_sub(p1)"),
    ),
    // multiplication that returns the (XOR) sum.
    ("mul-as-add", ScalarFaultKind::Replace("p0 ^ p1")),
    // the operation computed in the AES field (reduction polynomial 0x11B)
    // instead of the Reed-Solomon one (0x11D): still a field, wrong tables.
    (
        "alt-poly",
        ScalarFaultKind::Replace("{k}::Field::new(0x11B).{e}({args})"),
    ),
    // the antilog index is off by one: every non-zero result is multiplied by
    // the generator 2 (ALOG[i + 1] instead of ALOG[i]).
    (
        "generator-shift",
        ScalarFaultKind::Post("if r == 0 { r } else { {k}::multiply(r, 2) }"),
    ),
    // the exponent is reduced modulo 256 instead of the group order 255.
    ("exp-mod-256", ScalarFaultKind::PreLast("p % 256")),
    ("missing-error", ScalarFaultKind::MissingError),
];

fn scalar_fault(name: &str) -> Option<ScalarFaultKind> {
    SCALAR_FAULTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, k)| *k)
}

/// The generated `Fault` enum, restricted to `used` faults.  For a package
/// that uses exactly the original five, this is byte-for-byte the text the
/// prelude carried before faults became data (ct-compare's checked-in harness
/// proves it).
fn fault_block(used: &BTreeSet<String>) -> String {
    let list: Vec<(&str, &str)> = FAULTS
        .iter()
        .copied()
        .chain(V1_FAULTS.iter().map(|(n, v, _)| (*n, *v)))
        .chain(WXA_FAULTS.iter().copied())
        .chain(WXH_FAULTS.iter().copied())
        .chain(WXE_FAULTS.iter().copied())
        .chain(WXG_FAULTS.iter().copied())
        .chain(WXF_FAULTS.iter().copied())
        .filter(|(n, _)| used.contains(*n))
        .collect();
    let mut s = String::new();
    s.push_str("/// Deliberate adapter faults (VER04h section 6). `None` is the real adapter.\n");
    s.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum Fault {\n    None,\n");
    for (_, v) in &list {
        let _ = writeln!(s, "    {v},");
    }
    s.push_str(
        "}\n\nimpl Fault {\n    pub fn name(self) -> &'static str {\n        match self {\n            Fault::None => \"none\",\n",
    );
    for (n, v) in &list {
        let _ = writeln!(s, "            Fault::{v} => \"{n}\",");
    }
    s.push_str(
        "        }\n    }\n    pub fn parse(text: &str) -> Option<Fault> {\n        [\n            Fault::None,\n",
    );
    for (_, v) in &list {
        let _ = writeln!(s, "            Fault::{v},");
    }
    s.push_str("        ]\n        .into_iter()\n        .find(|f| f.name() == text)\n    }\n}\n");
    s
}

/// Expand the prelude: `//@@FAULTS@@` becomes the generated fault block and
/// `//@if <feature>` ... `//@endif` regions are kept only when the feature is
/// enabled (marker lines never reach the output).  Regions nest: a line is kept
/// only if every enclosing region is.  A document enables exactly one of the
/// features `v0` and `v1`, so a v0 document's output is the v0 text unchanged.
fn expand_prelude(faults: &str, features: &BTreeSet<&str>) -> String {
    let mut out = String::new();
    let mut stack: Vec<(bool, bool)> = Vec::new();
    let mut skip_empty_after_disabled_state_roles = false;
    for line in PRELUDE.lines() {
        let condition = line
            .strip_prefix("//@if ")
            .map(|feature| (feature.trim(), false))
            .or_else(|| line.strip_prefix("//@ifnot ").map(|feature| (feature.trim(), true)));
        if let Some((feature, negated)) = condition {
            let outer = stack.last().map(|(active, _)| *active).unwrap_or(true);
            let feature_enabled = features.contains(feature);
            let enabled = outer && if negated { !feature_enabled } else { feature_enabled };
            stack.push((enabled, !negated && feature == "state_roles" && !enabled));
            continue;
        }
        if line == "//@endif" {
            if stack
                .pop()
                .is_some_and(|(_, disabled_state_roles)| disabled_state_roles)
            {
                skip_empty_after_disabled_state_roles = true;
            }
            continue;
        }
        if !stack.last().map(|(active, _)| *active).unwrap_or(true) {
            continue;
        }
        if skip_empty_after_disabled_state_roles && line.is_empty() && out.ends_with("\n\n") {
            skip_empty_after_disabled_state_roles = false;
            continue;
        }
        skip_empty_after_disabled_state_roles = false;
        if line == "//@@FAULTS@@" {
            out.push_str(faults);
        } else if line == "//@@EXHAUSTIVE_BODY@@" {
            if features.contains("d202_exh") {
                out.push_str(
                    "    let (verdict, stats, _) = exhaustive_core(tys, admit, |env, fault| exhaustive_bool_case(holds, env, fault), fault);\n    (verdict, stats)\n",
                );
            } else {
                out.push_str(
                    r#"    let mut stats = Stats::default();
    // Check the budget BEFORE materialising any domain: a hostile width would
    // otherwise allocate gigabytes first and be refused afterwards.
    if !within_budget(tys) {
        return (
            Verdict::fail("corpus-malformed", "exhaustive domain exceeds the budget"),
            stats,
        );
    }
    let domains: Vec<Vec<V>> = tys.iter().map(|t| domain(*t)).collect();
    let mut idx = vec![0usize; domains.len()];
    loop {
        let env: Vec<V> = idx.iter().zip(&domains).map(|(i, d)| d[*i].clone()).collect();
        if admit(&env) {
            stats.cases += 1;
            if !holds(&env, fault) {
                return (
                    Verdict::fail(
                        "property-counterexample",
                        counterexample_message("exhaustive suite falsified the claim", &env),
                    ),
                    stats,
                );
            }
        } else {
            stats.discarded += 1;
        }
        let mut pos = idx.len();
        loop {
            if pos == 0 {
                if stats.cases == 0 {
                    return (
                        Verdict::fail("property-exhausted", "refinement admitted no case"),
                        stats,
                    );
                }
                return (Verdict::Pass, stats);
            }
            pos -= 1;
            idx[pos] += 1;
            if idx[pos] < domains[pos].len() {
                break;
            }
            idx[pos] = 0;
        }
    }
"#,
                );
            }
        } else if line.contains("//@@STATE_ROLE_PUBLICATION_GUARD@@") {
            let guard = if features.contains("state_roles") {
                "\n        && publication.source_sha256.len() == 64\n        && publication.source_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())\n        && STATE_ROLE_BINDINGS_SHA256.len() == 64\n        && STATE_ROLE_BINDINGS_SHA256.bytes().all(|byte| byte.is_ascii_hexdigit());"
            } else {
                ";"
            };
            out.push_str(&line.replace("//@@STATE_ROLE_PUBLICATION_GUARD@@", guard));
            out.push('\n');
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Operation adapters
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    BytesEq,
    FixedEq,
    U64Eq,
    Select,
    /// Scalar-parameter operation returning `U8` (`fallible == false`) or
    /// `Result<U8, E>` through panic normalization (`fallible == true`).
    Scalar {
        fallible: bool,
    },
    /// v1: scalar parameters (fixed-width integers, `Nat`) and a fixed-width,
    /// `Bool`, `Nat`, `Option` or `Result` result.
    ScalarV1(RetV1),
    /// WX-A: a signature that mentions a tuple, record or variant, converted to
    /// and from the host through the bindings' `struct`/`enum`/`ret=` data.
    Composite,
    /// WX-G: an operation with an `inout` parameter, called with a host `&mut`
    /// and read back (VER04k section 4.6).
    Inout,
    /// WX-F: a driven operation, executed as a constructor/step/finish
    /// protocol instead of one export call.
    Driver,
}

impl Shape {
    /// Does the shape's adapter obey a fault only while its operation is the
    /// one under attack (the `scoped` mechanism)?
    fn scoped(self) -> bool {
        matches!(
            self,
            Shape::Scalar { .. }
                | Shape::ScalarV1(_)
                | Shape::Composite
                | Shape::Inout
                | Shape::Driver
        )
    }
}

impl Shape {
    /// Faults a fixed shape owns.  The scalar shape owns none: its faults are
    /// the ones the operation's binding names (`negative_controls`).
    fn faults(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Shape::Scalar { .. }
            | Shape::ScalarV1(_)
            | Shape::Composite
            | Shape::Inout
            | Shape::Driver => &[],
            Shape::BytesEq | Shape::FixedEq => &[
                ("invert", "Fault::Invert"),
                ("ignore-last-byte", "Fault::IgnoreLastByte"),
            ],
            Shape::U64Eq => &[
                ("invert", "Fault::Invert"),
                ("ignore-high-bit", "Fault::IgnoreHighBit"),
            ],
            Shape::Select => &[
                ("swap-choice", "Fault::SwapChoice"),
                ("missing-error", "Fault::MissingError"),
            ],
        }
    }
}

fn shape_of<'a>(op: &OpDecl<'a>, v1: bool, env: &TyEnv<'a>) -> Result<Shape, CodegenError> {
    if v1 && op.params.iter().any(|p| p.inout) {
        return Ok(Shape::Inout);
    }
    if v1
        && (op
            .params
            .iter()
            .any(|p| env.has_composite(&p.param_type, 0))
            || env.has_composite(&op.return_type, 0))
    {
        return Ok(Shape::Composite);
    }
    let tys: Result<Vec<Ty>, _> = op
        .params
        .iter()
        .map(|p| ty_of_op_param(p, v1, env))
        .collect();
    let tys = tys?;
    if v1 {
        let scalar_params = !tys.is_empty()
            && tys
                .iter()
                .all(|t| matches!(t, Ty::Fx(_) | Ty::Nat | Ty::NatCount));
        if scalar_params && op.static_params.is_empty() && !op.is_fresh {
            if let Some(ret) = v1_ret(&op.return_type) {
                return Ok(Shape::ScalarV1(ret));
            }
        }
    }
    let returns_bool = matches!(&op.return_type, TypeExpr::Named { name: "Bool", .. });
    let returns_result = matches!(&op.return_type, TypeExpr::Result { .. });
    match (
        op.static_params.len(),
        tys.as_slice(),
        returns_bool,
        returns_result,
    ) {
        (0, [Ty::Bytes, Ty::Bytes], true, _) => Ok(Shape::BytesEq),
        (1, [Ty::BytesN(_), Ty::BytesN(_)], true, _) => Ok(Shape::FixedEq),
        (0, [Ty::U64, Ty::U64], true, _) => Ok(Shape::U64Eq),
        (0, [Ty::Bytes, Ty::Bytes, Ty::Bool], _, true) if op.is_fresh => Ok(Shape::Select),
        (0, ps, _, _)
            if !ps.is_empty()
                && ps.iter().all(|t| matches!(t, Ty::U8 | Ty::U64 | Ty::Nat))
                && !op.is_fresh
                && (returns_u8(&op.return_type) || returns_result_u8(&op.return_type)) =>
        {
            Ok(Shape::Scalar {
                fallible: returns_result_u8(&op.return_type),
            })
        }
        // WX-H (VER04j section 14.2 item 35): any other v1 signature (a `Bytes`
        // result, a `Bytes` parameter beside a number, ...) goes through the
        // composite adapter, whose host conversions say what is supported.
        _ if v1 => Ok(Shape::Composite),
        _ => Err(unsupported(
            format!(
                "operation `{}` has a signature with no adapter shape",
                op.name
            ),
            op.span,
        )),
    }
}

/// Validate the fault selector against the same adapter shape in both the
/// static registration planner and Rust producer. This is deliberately a
/// metadata check; it never renders an adapter.
fn validate_fault_shape_eligibility(
    op: &OpDecl<'_>,
    shape: Shape,
    binding: &OpBinding,
) -> Result<(), CodegenError> {
    if shape == Shape::Select {
        select_error_case(
            op,
            binding
                .error_normalization
                .as_ref()
                .map(|n| n.error_case.as_str()),
        )?;
    }
    for fault in &binding.negative_controls {
        if fault_variant(fault).is_none() {
            return Err(unsupported(
                format!("unknown fault `{fault}` for `{}`", op.name),
                op.span,
            ));
        }
        // A fixed adapter emits its built-in fault roster. Do not silently
        // replace a binding's inapplicable selector with that roster.
        let fixed_faults = shape.faults();
        if !fixed_faults.is_empty() && !fixed_faults.iter().any(|(name, _)| name == fault) {
            return Err(unsupported(
                format!(
                    "fault `{fault}` does not apply to fixed adapter `{}`",
                    op.name
                ),
                op.span,
            ));
        }
        if (WXH_FAULTS.iter().any(|(name, _)| name == fault)
            || D021_FAULTS.contains(&fault.as_str()))
            && shape != Shape::Composite
        {
            return Err(unsupported(
                format!(
                    "fault `{fault}` of operation `{}` needs a composite-adapter operation",
                    op.name
                ),
                op.span,
            ));
        }
        if WXG_FAULTS.iter().any(|(name, _)| name == fault) && shape != Shape::Inout {
            return Err(unsupported(
                format!(
                    "fault `{fault}` of operation `{}` needs an operation with an inout parameter",
                    op.name
                ),
                op.span,
            ));
        }
        match shape {
            Shape::Scalar { fallible } => {
                if scalar_fault(fault).is_none() {
                    return Err(unsupported(
                        format!(
                            "operation `{}` names unknown scalar fault `{fault}`",
                            op.name
                        ),
                        op.span,
                    ));
                }
                if fault == "missing-error" && !fallible {
                    return Err(unsupported(
                        format!(
                            "fault `missing-error` needs a fallible operation, `{}` is total",
                            op.name
                        ),
                        op.span,
                    ));
                }
            }
            Shape::ScalarV1(ret) => {
                if fault == "missing-error" {
                    if !matches!(ret, RetV1::Res(_)) {
                        return Err(unsupported(
                            format!(
                                "fault `missing-error` needs a fallible operation, `{}` is total",
                                op.name
                            ),
                            op.span,
                        ));
                    }
                } else if v1_fault(fault).is_none() {
                    return Err(unsupported(
                        format!("operation `{}` names unknown v1 fault `{fault}`", op.name),
                        op.span,
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn returns_u8(t: &TypeExpr<'_>) -> bool {
    matches!(t, TypeExpr::Named { name: "U8", .. })
}

fn returns_result_u8(t: &TypeExpr<'_>) -> bool {
    matches!(t, TypeExpr::Result { ok_type, .. } if returns_u8(ok_type))
}

/// Operation parameters may carry a *named* width (`Bytes<N>`); treat it as
/// `BytesN(0)` for shape matching only.
fn ty_of_op_param<'a>(p: &Parameter<'a>, v1: bool, env: &TyEnv<'a>) -> Result<Ty, CodegenError> {
    match &p.param_type {
        TypeExpr::Bytes {
            width: Some(Width::Named(_)),
            ..
        } => Ok(Ty::BytesN(0)),
        TypeExpr::Bytes { .. }
        | TypeExpr::List { .. }
        | TypeExpr::Option { .. }
        | TypeExpr::Result { .. }
        | TypeExpr::Named { .. }
        | TypeExpr::Tuple { .. }
        | TypeExpr::Bits { .. } => ty_of(p, v1, env),
    }
}

fn select_error_case<'a>(
    op: &OpDecl<'_>,
    err_case: Option<&'a str>,
) -> Result<&'a str, CodegenError> {
    err_case.ok_or_else(|| CodegenError {
        code: DiagnosticCode::W0704,
        kind: CodegenErrorKind::MissingBinding(format!(
            "binding for `{}` has no error normalization",
            op.name
        )),
        span: op.span,
    })
}

fn adapter(
    op: &OpDecl<'_>,
    shape: Shape,
    export: &str,
    err_case: Option<&str>,
    widths: &BTreeSet<u64>,
) -> Result<String, CodegenError> {
    let n = op.name;
    let mut s = String::new();
    match shape {
        // Scalar operations are emitted by `scalar_adapter`/`scalar_adapter_v1`;
        // driven operations by `driver_gen::driver_adapter`.
        Shape::Scalar { .. }
        | Shape::ScalarV1(_)
        | Shape::Composite
        | Shape::Inout
        | Shape::Driver => {}
        Shape::BytesEq => {
            let _ = write!(
                s,
                "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n\
                 \x20   let (mut a, mut b) = (args[0].bytes().to_vec(), args[1].bytes().to_vec());\n\
                 \x20   if fault == Fault::IgnoreLastByte {{\n\
                 \x20       a = mask_last_byte(&a);\n\
                 \x20       b = mask_last_byte(&b);\n\
                 \x20   }}\n\
                 \x20   let r = {export}(&a, &b);\n\
                 \x20   V::Bool(if fault == Fault::Invert {{ !r }} else {{ r }})\n\
                 }}\n\n"
            );
        }
        Shape::FixedEq => {
            let _ = write!(
                s,
                "fn fixed_{n}<const N: usize>(a: &[u8], b: &[u8]) -> bool {{\n\
                 \x20   let a: &[u8; N] = a.try_into().expect(\"left width\");\n\
                 \x20   let b: &[u8; N] = b.try_into().expect(\"right width\");\n\
                 \x20   {export}(a, b)\n\
                 }}\n\n\
                 fn op_{n}(w: &[u64], args: &[V], fault: Fault) -> V {{\n\
                 \x20   let (mut a, mut b) = (args[0].bytes().to_vec(), args[1].bytes().to_vec());\n\
                 \x20   if fault == Fault::IgnoreLastByte {{\n\
                 \x20       a = mask_last_byte(&a);\n\
                 \x20       b = mask_last_byte(&b);\n\
                 \x20   }}\n\
                 \x20   let r = match w[0] {{\n"
            );
            for w in widths {
                let _ = writeln!(s, "        {w} => fixed_{n}::<{w}>(&a, &b),");
            }
            s.push_str(
                "        _ => panic!(\"no generated arm for this width\"),\n    };\n\
                 \x20   V::Bool(if fault == Fault::Invert { !r } else { r })\n}\n\n",
            );
        }
        Shape::U64Eq => {
            let _ = write!(
                s,
                "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n\
                 \x20   let (mut a, mut b) = (args[0].u64v(), args[1].u64v());\n\
                 \x20   if fault == Fault::IgnoreHighBit {{\n\
                 \x20       a &= !(1u64 << 63);\n\
                 \x20       b &= !(1u64 << 63);\n\
                 \x20   }}\n\
                 \x20   let r = {export}(a, b);\n\
                 \x20   V::Bool(if fault == Fault::Invert {{ !r }} else {{ r }})\n\
                 }}\n\n"
            );
        }
        Shape::Select => {
            let case = select_error_case(op, err_case)?;
            let _ = write!(
                s,
                "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n\
                 \x20   let a = args[0].bytes().to_vec();\n\
                 \x20   let b = args[1].bytes().to_vec();\n\
                 \x20   let mut choice = args[2].boolv();\n\
                 \x20   if fault == Fault::SwapChoice {{\n\
                 \x20       choice = !choice;\n\
                 \x20   }}\n\
                 \x20   match contained(|| {export}(&a, &b, choice)) {{\n\
                 \x20       Some(mut out) => {{\n\
                 \x20           let got = out.clone();\n\
                 \x20           if let Some(first) = out.first_mut() {{\n\
                 \x20               *first ^= 0xff;\n\
                 \x20           }}\n\
                 \x20           let alias = !out.is_empty()\n\
                 \x20               && (out.as_ptr() == a.as_ptr() || out.as_ptr() == b.as_ptr());\n\
                 \x20           let inputs_intact = a == args[0].bytes() && b == args[1].bytes();\n\
                 \x20           if alias || !inputs_intact {{\n\
                 \x20               V::Err(\"FRESHNESS_VIOLATION\".into())\n\
                 \x20           }} else {{\n\
                 \x20               V::Ok(Box::new(V::Bytes(got)))\n\
                 \x20           }}\n\
                 \x20       }}\n\
                 \x20       None if fault == Fault::MissingError => V::Ok(Box::new(V::Bytes(a))),\n\
                 \x20       None => V::Err(\"{case}\".into()),\n\
                 \x20   }}\n\
                 }}\n\n"
            );
        }
    }
    Ok(s)
}

fn scalar_v1_argument_types(
    op: &OpDecl<'_>,
    options: &EvidenceOptions,
    faults: &[String],
) -> Result<Vec<String>, CodegenError> {
    let n = op.name;
    let tys: Vec<Ty> = op
        .params
        .iter()
        .map(|p| ty_of_op_param(p, true, &TyEnv::default()))
        .collect::<Result<_, _>>()?;
    let given = options.arg_types.get(n);
    if let Some(g) = given {
        if g.len() != tys.len() {
            return Err(unsupported(
                format!(
                    "operation `{n}` arg_types has {} entries for {} parameters",
                    g.len(),
                    tys.len()
                ),
                op.span,
            ));
        }
    }
    let rts = tys
        .iter()
        .enumerate()
        .map(|(i, ty)| {
            rust_arg_type(ty, given.map(|g| g[i].as_str()))
                .map_err(|bad| unsupported(format!("argument type `{bad}` of `{n}`"), op.span))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if !rts.iter().any(|rt| rt.starts_with('i')) {
        if let Some(fault) = faults
            .iter()
            .find(|f| matches!(v1_fault(f), Some(V1Fault::PreAll(_))))
        {
            return Err(unsupported(
                format!("fault `{fault}` needs a signed argument, `{n}` has none"),
                op.span,
            ));
        }
    }
    Ok(rts)
}

/// Adapter for a scalar-parameter operation returning `U8` or `Result<U8, E>`.
///
/// Arguments are converted from the dynamic value to the export's Rust types
/// (a value that does not fit is a harness bug and panics outside any claim),
/// the real export is called, and the `u8` result is wrapped as `V::Nat` (or
/// `Ok`/`Err` for a fallible operation whose declared panic becomes `err_case`).
/// Each fault the binding lists adds one `match fault` arm; with `Fault::None`
/// the adapter is exactly `export(p0, p1, ...)`.
fn scalar_adapter(
    op: &OpDecl<'_>,
    fallible: bool,
    export: &str,
    err_case: Option<&str>,
    faults: &[String],
    options: &EvidenceOptions,
) -> Result<String, CodegenError> {
    let n = op.name;
    let tys: Vec<Ty> = op
        .params
        .iter()
        .map(|p| ty_of_op_param(p, false, &TyEnv::default()))
        .collect::<Result<_, _>>()?;
    let given = options.arg_types.get(n);
    if let Some(g) = given {
        if g.len() != tys.len() {
            return Err(unsupported(
                format!(
                    "operation `{n}` arg_types has {} entries for {} parameters",
                    g.len(),
                    tys.len()
                ),
                op.span,
            ));
        }
    }
    let mut conv = String::new();
    let mut names = Vec::new();
    for (i, t) in tys.iter().enumerate() {
        let default = match t {
            Ty::U8 => "u8",
            Ty::U64 => "u64",
            _ => "u32",
        };
        let rt = given.map(|g| g[i].as_str()).unwrap_or(default);
        if !["u8", "u16", "u32", "u64"].contains(&rt) {
            return Err(unsupported(
                format!("argument type `{rt}` of `{n}`"),
                op.span,
            ));
        }
        if rt == "u64" {
            let _ = writeln!(conv, "    let p{i} = args[{i}].u64v();");
        } else {
            let _ = writeln!(
                conv,
                "    let p{i} = {rt}::try_from(args[{i}].u64v()).expect(\"argument {i} of {n} fits {rt}\");"
            );
        }
        names.push(format!("p{i}"));
    }
    let arglist = names.join(", ");
    let subst = |t: &str| {
        t.replace("{k}", &options.package_crate)
            .replace("{e}", export)
            .replace("{args}", &arglist)
    };
    let mut pre = String::new();
    let mut replace_arms = String::new();
    let mut post_arms = String::new();
    let mut missing = false;
    let last = tys.len() - 1;
    for f in faults {
        let (Some(variant), Some(kind)) = (fault_variant(f), scalar_fault(f)) else {
            return Err(unsupported(
                format!("operation `{n}` names unknown scalar fault `{f}`"),
                op.span,
            ));
        };
        match kind {
            ScalarFaultKind::Replace(t) => {
                let _ = writeln!(
                    replace_arms,
                    "            Fault::{variant} => {},",
                    subst(t)
                );
            }
            ScalarFaultKind::Post(t) => {
                let _ = writeln!(post_arms, "            Fault::{variant} => {},", subst(t));
            }
            ScalarFaultKind::PreLast(t) => {
                let _ = writeln!(
                    pre,
                    "    let p{last} = if fault == Fault::{variant} {{ let p = p{last}; {} }} else {{ p{last} }};",
                    subst(t)
                );
            }
            ScalarFaultKind::MissingError => {
                if !fallible {
                    return Err(unsupported(
                        format!("fault `missing-error` needs a fallible operation, `{n}` is total"),
                        op.span,
                    ));
                }
                missing = true;
            }
        }
    }
    let mut compute = String::new();
    let _ = write!(
        compute,
        "let r: u8 = match fault {{\n{replace_arms}            _ => {export}({arglist}),\n        }};\n"
    );
    if !post_arms.is_empty() {
        let _ = write!(
            compute,
            "        let r: u8 = match fault {{\n{post_arms}            _ => r,\n        }};\n"
        );
    }
    // The adapter obeys a fault only when it is the attacked operation (or no
    // operation is singled out, as in a global WARRANT_EVIDENCE_FAULT run).
    let _ = writeln!(conv, "    let fault = fault_for(\"{n}\", fault);");
    let mut s = String::new();
    if fallible {
        let case = err_case.ok_or_else(|| CodegenError {
            code: DiagnosticCode::W0704,
            kind: CodegenErrorKind::MissingBinding(format!(
                "binding for `{n}` has no error normalization"
            )),
            span: op.span,
        })?;
        let _ = write!(
            s,
            "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n{conv}{pre}\
             \x20   match contained(|| {{\n        {compute}        r\n    }}) {{\n\
             \x20       Some(r) => V::Ok(Box::new(V::Nat(u64::from(r)))),\n"
        );
        if missing {
            s.push_str(
                "        None if fault == Fault::MissingError => V::Ok(Box::new(V::Nat(0))),\n",
            );
        }
        let _ = write!(
            s,
            "        None => V::Err(\"{case}\".into()),\n    }}\n}}\n\n"
        );
    } else {
        let _ = write!(
            s,
            "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n{conv}{pre}\
             \x20   {compute}    V::Nat(u64::from(r))\n}}\n\n"
        );
    }
    Ok(s)
}

// ---------------------------------------------------------------------------
// WX-B / WX-C scalar adapters and faults (v1 documents only)
// ---------------------------------------------------------------------------

/// What a v1 scalar export returns, as the Warrant return type declares it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RetV1 {
    /// A fixed-width integer (`U32`, `I8`, ...).
    Fixed(FixedTy),
    Bool,
    /// A `Nat` count (`popcount`, `clz`, `ctz`).
    Nat,
    /// `Option<T>` (the `try<T>` shape).
    Opt(FixedTy),
    /// `Result<T, E>` through panic normalisation.
    Res(FixedTy),
}

/// How a v1 fault rewrites the adapter.  Templates are Rust source over:
/// `{k}` the package crate, `{e}` the export, `{args}` the converted arguments
/// `p0, p1, ...`, `{t}` the Rust type of the first argument, `{u}` its unsigned
/// counterpart, `{w}` its width in bits, `{rt}`/`{ru}`/`{half}` the result type,
/// its unsigned counterpart and the type one width narrower, and `{pt}` (only
/// in [`V1Fault::PreAll`]) the Rust type of the argument being rewritten.
#[derive(Clone, Copy)]
enum V1Fault {
    /// The call is replaced by the expression.
    Replace(&'static str),
    /// The result `r` is rewritten by the expression.
    Post(&'static str),
    /// The last argument `p` is rewritten.
    PreLast(&'static str),
    /// Every signed argument `p` is rewritten.
    PreAll(&'static str),
}

/// The faults of VER04j sections 2.7 and 3.7.  The arithmetic-shaped ones
/// carry the operator in their name (`saturate-add`), because an adapter is
/// told what the operation *is* only through its binding; the rest need no
/// operator.
const V1_FAULTS: &[(&str, &str, V1Fault)] = &[
    // saturating instead of wrapping arithmetic
    (
        "saturate-add",
        "SaturateAdd",
        V1Fault::Replace("p0.saturating_add(p1)"),
    ),
    (
        "saturate-sub",
        "SaturateSub",
        V1Fault::Replace("p0.saturating_sub(p1)"),
    ),
    (
        "saturate-mul",
        "SaturateMul",
        V1Fault::Replace("p0.saturating_mul(p1)"),
    ),
    // overflow returns 0
    (
        "trap-as-zero-add",
        "TrapAsZeroAdd",
        V1Fault::Replace("p0.checked_add(p1).unwrap_or(0)"),
    ),
    (
        "trap-as-zero-sub",
        "TrapAsZeroSub",
        V1Fault::Replace("p0.checked_sub(p1).unwrap_or(0)"),
    ),
    (
        "trap-as-zero-mul",
        "TrapAsZeroMul",
        V1Fault::Replace("p0.checked_mul(p1).unwrap_or(0)"),
    ),
    // the adapter computes one width narrower
    ("narrow-width", "NarrowWidth", V1Fault::Post("{narrow}")),
    // a signed value compared as unsigned: x ^ MIN maps signed order to
    // unsigned order, so the honest export then orders the unsigned values
    (
        "sign-confuse",
        "SignConfuse",
        V1Fault::PreAll("p ^ {pt}::MIN"),
    ),
    // a `try`-shaped op accepts max + 1 and min - 1
    (
        "off-by-one-range",
        "OffByOneRange",
        V1Fault::Post(
            "if r.is_none() && (p0 as i128 == {rt}::MAX as i128 + 1 || p0 as i128 == {rt}::MIN as i128 - 1) { Some(p0 as {rt}) } else { r }",
        ),
    ),
    // shift count reduced modulo the width (x86, wrapping_shl)
    ("shift-mask", "ShiftMask", V1Fault::PreLast("p % {w}")),
    // a count >= w returns the value unshifted (a C undefined-behaviour outcome)
    (
        "shift-ub",
        "ShiftUb",
        V1Fault::Replace("if p1 >= {w} { p0 } else { {e}({args}) }"),
    ),
    // rotation computed as a shift: zero fill
    (
        "rotate-as-shift-left",
        "RotateAsShiftLeft",
        V1Fault::Replace("if p1 >= {w} { 0 } else { p0 << p1 }"),
    ),
    (
        "rotate-as-shift-right",
        "RotateAsShiftRight",
        V1Fault::Replace("if p1 >= {w} { 0 } else { ((p0 as {u}) >> p1) as {t} }"),
    ),
    // arithmetic right shift computed as a logical one
    (
        "sar-as-shr",
        "SarAsShr",
        V1Fault::Replace("if p1 >= {w} { 0 } else { ((p0 as {u}) >> p1) as {t} }"),
    ),
    // popcount that counts only the low w - 1 bits
    (
        "popcount-off",
        "PopcountOff",
        V1Fault::Replace("((p0 as {u}) & ({u}::MAX >> 1)).count_ones()"),
    ),
];

fn v1_fault(name: &str) -> Option<V1Fault> {
    V1_FAULTS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, k)| *k)
}

/// The Rust name of a parameter's native type: the binding's `args=` entry, or
/// the type matching the Warrant type (`Nat` is `u32`).
fn rust_arg_type(t: &Ty, given: Option<&str>) -> Result<String, String> {
    let default = match t {
        Ty::Fx(f) | Ty::FxEdge(f) => f.suffix(),
        _ => "u32",
    };
    let rt = given.unwrap_or(default);
    if FixedTy::from_suffix(rt).is_none() {
        return Err(rt.to_string());
    }
    Ok(rt.to_string())
}

/// `{u}` for a Rust integer type name (`i16` becomes `u16`).
fn unsigned_of(rt: &str) -> String {
    format!("u{}", &rt[1..])
}

fn v1_ret(t: &TypeExpr<'_>) -> Option<RetV1> {
    let fixed = |t: &TypeExpr<'_>| match t {
        TypeExpr::Named { name, .. } => FixedTy::from_name(name),
        TypeExpr::Bytes { .. }
        | TypeExpr::List { .. }
        | TypeExpr::Option { .. }
        | TypeExpr::Result { .. }
        | TypeExpr::Tuple { .. }
        | TypeExpr::Bits { .. } => None,
    };
    match t {
        TypeExpr::Named { name: "Bool", .. } => Some(RetV1::Bool),
        TypeExpr::Named { name: "Nat", .. } => Some(RetV1::Nat),
        TypeExpr::Option { inner, .. } => fixed(inner).map(RetV1::Opt),
        TypeExpr::Result { ok_type, .. } => fixed(ok_type).map(RetV1::Res),
        other @ TypeExpr::Bytes { .. }
        | other @ TypeExpr::List { .. }
        | other @ TypeExpr::Named { .. }
        | other @ TypeExpr::Tuple { .. }
        | other @ TypeExpr::Bits { .. } => fixed(other).map(RetV1::Fixed),
    }
}

/// Adapter for a scalar-parameter operation of a v1 document: parameters are
/// fixed-width integers or `Nat`s, the result is a fixed-width integer, `Bool`,
/// `Nat`, `Option<T>` or `Result<T, E>`.  Arguments are range-checked into the
/// export's Rust types (a value that does not fit is a harness bug and panics
/// outside any claim); every fault the binding lists adds one `match fault` arm,
/// so with `Fault::None` the adapter is exactly `export(p0, p1, ...)`.
fn scalar_adapter_v1(
    op: &OpDecl<'_>,
    ret: RetV1,
    export: &str,
    err_case: Option<&str>,
    faults: &[String],
    options: &EvidenceOptions,
) -> Result<String, CodegenError> {
    let n = op.name;
    let rts = scalar_v1_argument_types(op, options, faults)?;
    let mut conv = String::new();
    let mut names = Vec::new();
    for (i, rt) in rts.iter().enumerate() {
        let _ = writeln!(
            conv,
            "    let p{i} = {rt}::try_from(args[{i}].int()).expect(\"argument {i} of {n} fits {rt}\");"
        );
        names.push(format!("p{i}"));
    }
    let arglist = names.join(", ");
    let t0 = rts[0].clone();
    let result_rt = match ret {
        RetV1::Fixed(f) | RetV1::Opt(f) | RetV1::Res(f) => f.suffix().to_string(),
        RetV1::Nat | RetV1::Bool => "u32".to_string(),
    };
    let half = match result_rt.as_str() {
        "u16" => "u8".to_string(),
        "i16" => "i8".to_string(),
        r if r.len() == 3 => format!("{}{}", &r[..1], r[1..].parse::<u32>().unwrap_or(8) / 2),
        _ => "u8".to_string(),
    };
    let narrow = if result_rt.ends_with('8') {
        "r & 0x0f".to_string()
    } else {
        format!("(r as {half}) as {result_rt}")
    };
    let subst = |t: &str| {
        t.replace("{narrow}", &narrow)
            .replace("{k}", &options.package_crate)
            .replace("{e}", export)
            .replace("{args}", &arglist)
            .replace("{t}", &t0)
            .replace("{u}", &unsigned_of(&t0))
            .replace("{w}", &t0[1..])
            .replace("{rt}", &result_rt)
            .replace("{ru}", &unsigned_of(&result_rt))
            .replace("{half}", &half)
    };
    let mut pre = String::new();
    let mut replace_arms = String::new();
    let mut post_arms = String::new();
    let mut missing = false;
    let last = rts.len() - 1;
    for f in faults {
        if f == "missing-error" {
            if !matches!(ret, RetV1::Res(_)) {
                return Err(unsupported(
                    format!("fault `missing-error` needs a fallible operation, `{n}` is total"),
                    op.span,
                ));
            }
            missing = true;
            continue;
        }
        let (Some(variant), Some(kind)) = (fault_variant(f), v1_fault(f)) else {
            return Err(unsupported(
                format!("operation `{n}` names unknown v1 fault `{f}`"),
                op.span,
            ));
        };
        match kind {
            V1Fault::Replace(t) => {
                let _ = writeln!(
                    replace_arms,
                    "            Fault::{variant} => {},",
                    subst(t)
                );
            }
            V1Fault::Post(t) => {
                let _ = writeln!(post_arms, "            Fault::{variant} => {},", subst(t));
            }
            V1Fault::PreLast(t) => {
                let _ = writeln!(
                    pre,
                    "    let p{last} = if fault == Fault::{variant} {{ let p = p{last}; {} }} else {{ p{last} }};",
                    subst(t)
                );
            }
            V1Fault::PreAll(t) => {
                for (i, rt) in rts.iter().enumerate() {
                    if !rt.starts_with('i') {
                        continue;
                    }
                    let body = subst(t).replace("{pt}", rt);
                    let _ = writeln!(
                        pre,
                        "    let p{i} = if fault == Fault::{variant} {{ let p = p{i}; {body} }} else {{ p{i} }};"
                    );
                }
            }
        }
    }
    let mut compute = String::new();
    let _ = write!(
        compute,
        "let r = match fault {{\n{replace_arms}            _ => {export}({arglist}),\n        }};\n"
    );
    if !post_arms.is_empty() {
        let _ = write!(
            compute,
            "        let r = match fault {{\n{post_arms}            _ => r,\n        }};\n"
        );
    }
    let _ = writeln!(conv, "    let fault = fault_for(\"{n}\", fault);");
    let wrap = |expr: &str, fty: FixedTy| format!("V::Fixed(F::{}, {expr} as i128)", fty.name());
    let mut s = String::new();
    match ret {
        RetV1::Res(f) => {
            let case = err_case.ok_or_else(|| CodegenError {
                code: DiagnosticCode::W0704,
                kind: CodegenErrorKind::MissingBinding(format!(
                    "binding for `{n}` has no error normalization"
                )),
                span: op.span,
            })?;
            let _ = write!(
                s,
                "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n{conv}{pre}\
                 \x20   match contained(|| {{\n        {compute}        r\n    }}) {{\n\
                 \x20       Some(r) => V::Ok(Box::new({})),\n",
                wrap("r", f)
            );
            if missing {
                let _ = writeln!(
                    s,
                    "        None if fault == Fault::MissingError => V::Ok(Box::new({})),",
                    wrap("0", f)
                );
            }
            let _ = write!(
                s,
                "        None => V::Err(\"{case}\".into()),\n    }}\n}}\n\n"
            );
        }
        _ => {
            let result = match ret {
                RetV1::Fixed(f) => wrap("r", f),
                RetV1::Bool => "V::Bool(r)".to_string(),
                RetV1::Nat => "V::Int(r as i128)".to_string(),
                RetV1::Opt(f) => format!(
                    "V::Opt(r.map(|x| Box::new(V::Fixed(F::{}, x as i128))))",
                    f.name()
                ),
                RetV1::Res(_) => unreachable!(),
            };
            let _ = write!(
                s,
                "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{\n{conv}{pre}\
                 \x20   {compute}    {result}\n}}\n\n"
            );
        }
    }
    Ok(s)
}

// ---------------------------------------------------------------------------
// WX-A composite adapters (VER04j sections 4.6 and 4.8)
// ---------------------------------------------------------------------------

/// The host type a Warrant type maps to when the bindings do not say
/// (scalars, tuples of them, `Option`, `List`); records and variants must be
/// declared with a `struct` or `enum` line.
fn default_host(t: &Ty) -> Result<HostTy, String> {
    Ok(match t {
        Ty::Fx(f) | Ty::FxEdge(f) => HostTy::Int(f.suffix().to_string()),
        Ty::Nat | Ty::NatCount => HostTy::Int("u32".into()),
        Ty::Bool => HostTy::Bool,
        Ty::Bytes | Ty::BytesN(_) => HostTy::Bytes,
        Ty::Tuple(cs) => HostTy::Tuple(cs.iter().map(default_host).collect::<Result<_, _>>()?),
        Ty::Opt(t) => HostTy::Opt(Box::new(default_host(t)?)),
        Ty::List(t) => HostTy::List(Box::new(default_host(t)?)),
        Ty::Data { name, .. } => HostTy::Named(name.clone()),
        other => return Err(format!("no default host type for {other:?}")),
    })
}

/// State of one conversion-code generation: the declared host types and a
/// counter that makes every generated variable name unique.
struct HostCx<'h> {
    /// The operation being adapted (named in a length-check message).
    op: String,
    spec: &'h HostSpec,
    /// Warrant record name -> field names, to bind host struct fields by name.
    fields: &'h BTreeMap<String, Vec<String>>,
    ctr: usize,
}

/// A host struct's field names must be the record's field names (or the
/// positional indexes of a tuple struct): binding by position alone would let
/// `fields=b:u8,a:u8` silently swap two fields.
fn check_field_names(
    record: &str,
    host: &[crate::binding::HostField],
    hc: &HostCx<'_>,
) -> Result<(), String> {
    let Some(names) = hc.fields.get(record) else {
        return Ok(());
    };
    for (i, (hf, want)) in host.iter().zip(names).enumerate() {
        if hf.name != *want && hf.name != i.to_string() {
            return Err(format!(
                "struct `{record}` field {i} is `{}`, the record's field is `{want}`",
                hf.name
            ));
        }
    }
    Ok(())
}

impl HostCx<'_> {
    fn fresh(&mut self, prefix: &str) -> String {
        self.ctr += 1;
        format!("{prefix}{}", self.ctr)
    }
}

fn is_numeric(t: &Ty) -> bool {
    matches!(t, Ty::Fx(_) | Ty::FxEdge(_) | Ty::Nat | Ty::NatCount)
}

/// Rust source converting the model value at `place` (an expression of type
/// `&V`) into host type `h`.  A scalar the host integer cannot hold raises
/// `Unreachable` (see `host`), never narrows.  `top` marks a parameter, which
/// is passed to the export by reference where the host type is `bytes`.
fn to_host(
    t: &Ty,
    h: &HostTy,
    place: &str,
    top: bool,
    hc: &mut HostCx<'_>,
) -> Result<String, String> {
    match (t, h) {
        (Ty::Fx(f) | Ty::FxEdge(f), HostTy::Int(rt)) if rt == f.suffix() => {
            Ok(format!("host::<{rt}>({place}.int())"))
        }
        (Ty::Nat | Ty::NatCount, HostTy::Int(rt)) if rt.starts_with('u') => {
            Ok(format!("host::<{rt}>({place}.int())"))
        }
        (Ty::Bool, HostTy::Bool) => Ok(format!("{place}.boolv()")),
        (Ty::Bytes | Ty::BytesN(_), HostTy::Bytes) => Ok(if top {
            format!("{place}.bytes()")
        } else {
            format!("{place}.bytes().to_vec()")
        }),
        // WX-N: the model value narrows to `[u8; N]` by `try_from`; a value of any
        // other length is unreachable by type (the harness's own signal), never
        // truncated or padded.  A top-level parameter is passed by reference, as
        // `bytes` is.
        (Ty::BytesN(n), HostTy::BytesN(m)) if n == m => {
            let arr = format!(
                "<[u8; {n}]>::try_from({place}.bytes()).unwrap_or_else(|_| std::panic::panic_any(Unreachable))"
            );
            Ok(if top { format!("&{arr}") } else { arr })
        }
        (Ty::Tuple(cs), HostTy::Tuple(hs)) if cs.len() == hs.len() => {
            let mut parts = Vec::new();
            for (i, (c, h)) in cs.iter().zip(hs).enumerate() {
                parts.push(to_host(c, h, &format!("{place}.tup()[{i}]"), false, hc)?);
            }
            Ok(format!("({})", parts.join(", ")))
        }
        (Ty::Data { name, ctors, .. }, HostTy::Named(hn)) if hn == name => {
            let decl = hc
                .spec
                .types
                .get(hn)
                .ok_or_else(|| format!("host type `{hn}` is not declared"))?;
            let path = decl.path.clone();
            match &decl.shape {
                HostShape::Struct(hfields) => {
                    if ctors.len() != 1 || ctors[0].1.len() != hfields.len() {
                        return Err(format!("struct `{hn}` does not fit the record's fields"));
                    }
                    check_field_names(name, hfields, hc)?;
                    let mut parts = Vec::new();
                    for (i, (c, hf)) in ctors[0].1.iter().zip(hfields).enumerate() {
                        let v = to_host(c, &hf.ty, &format!("{place}.fields()[{i}]"), false, hc)?;
                        parts.push(format!("{}: {v}", hf.name));
                    }
                    Ok(format!("{path} {{ {} }}", parts.join(", ")))
                }
                HostShape::Enum(hctors) => {
                    if ctors.len() != hctors.len() {
                        return Err(format!(
                            "enum `{hn}` has a different number of constructors"
                        ));
                    }
                    let mut arms = String::new();
                    for (i, ((cname, cfields), (hname, hfields))) in
                        ctors.iter().zip(hctors).enumerate()
                    {
                        if cname != hname || cfields.len() != hfields.len() {
                            return Err(format!(
                                "enum `{hn}` constructor `{hname}` does not fit `{cname}`"
                            ));
                        }
                        let mut parts = Vec::new();
                        for (j, (c, hf)) in cfields.iter().zip(hfields).enumerate() {
                            let v =
                                to_host(c, &hf.ty, &format!("{place}.fields()[{j}]"), false, hc)?;
                            parts.push(format!("{}: {v}", hf.name));
                        }
                        let _ = write!(arms, "{i} => {path}::{hname} {{ {} }}, ", parts.join(", "));
                    }
                    Ok(format!(
                        "match {place}.ctor() {{ {arms}_ => unreachable!(\"constructor index\") }}"
                    ))
                }
            }
        }
        (Ty::Opt(c), HostTy::Opt(hh)) => {
            let x = hc.fresh("x");
            let inner = to_host(c, hh, &x, false, hc)?;
            Ok(format!("{place}.some_ref().map(|{x}| {inner})"))
        }
        (Ty::List(c), HostTy::List(hh)) => {
            let x = hc.fresh("x");
            let inner = to_host(c, hh, &x, false, hc)?;
            Ok(format!(
                "{place}.list().iter().map(|{x}| {inner}).collect::<Vec<_>>()"
            ))
        }
        _ => Err(format!(
            "host type {h:?} does not fit the Warrant type {t:?}"
        )),
    }
}

/// Rust source converting the host value `expr` (evaluated exactly once) into
/// a model value of type `t`.
fn from_host(t: &Ty, h: &HostTy, expr: &str, hc: &mut HostCx<'_>) -> Result<String, String> {
    match (t, h) {
        (Ty::Fx(f) | Ty::FxEdge(f), HostTy::Int(rt)) if rt == f.suffix() => {
            Ok(format!("V::Fixed(F::{}, ({expr}) as i128)", f.name()))
        }
        (Ty::Nat | Ty::NatCount, HostTy::Int(rt)) if rt.starts_with('u') => {
            Ok(format!("V::Int(({expr}) as i128)"))
        }
        (Ty::Bool, HostTy::Bool) => Ok(format!("V::Bool({expr})")),
        // WX-N: a `Bytes<N>` result must be exactly `N` bytes.  The check sits
        // outside the panic containment, so a wrong-length export fails the
        // harness instead of being compared as a (different) model value.
        (Ty::BytesN(n), HostTy::Bytes | HostTy::BytesN(_)) => {
            if matches!(h, HostTy::BytesN(m) if m != n) {
                return Err(format!(
                    "host type {h:?} does not fit the Warrant type {t:?}"
                ));
            }
            let op = hc.op.clone();
            let v = hc.fresh("b");
            Ok(format!(
                "{{ let {v}: Vec<u8> = ({expr}).to_vec(); if {v}.len() != {n} {{ panic!(\"operation `{op}`: the export returned {{}} bytes for a Bytes<{n}> result, which is not {n} bytes\", {v}.len()); }} V::Bytes({v}) }}"
            ))
        }
        (Ty::Bytes, HostTy::Bytes) => Ok(format!("V::Bytes(({expr}).to_vec())")),
        (Ty::Tuple(cs), HostTy::Tuple(hs)) if cs.len() == hs.len() => {
            let v = hc.fresh("t");
            let mut parts = Vec::new();
            for (i, (c, h)) in cs.iter().zip(hs).enumerate() {
                parts.push(from_host(c, h, &format!("{v}.{i}"), hc)?);
            }
            Ok(format!(
                "{{ let {v} = {expr}; V::Tup(vec![{}]) }}",
                parts.join(", ")
            ))
        }
        (Ty::Data { name, ctors, .. }, HostTy::Named(hn)) if hn == name => {
            let decl = hc
                .spec
                .types
                .get(hn)
                .ok_or_else(|| format!("host type `{hn}` is not declared"))?;
            let path = decl.path.clone();
            match &decl.shape {
                HostShape::Struct(hfields) => {
                    if ctors.len() != 1 || ctors[0].1.len() != hfields.len() {
                        return Err(format!("struct `{hn}` does not fit the record's fields"));
                    }
                    check_field_names(name, hfields, hc)?;
                    let v = hc.fresh("s");
                    let mut parts = Vec::new();
                    for (c, hf) in ctors[0].1.iter().zip(hfields) {
                        parts.push(from_host(c, &hf.ty, &format!("{v}.{}", hf.name), hc)?);
                    }
                    Ok(format!(
                        "{{ let {v} = {expr}; V::Con(\"{name}\", 0, \"{}\", vec![{}]) }}",
                        ctors[0].0,
                        parts.join(", ")
                    ))
                }
                HostShape::Enum(hctors) => {
                    if ctors.len() != hctors.len() {
                        return Err(format!(
                            "enum `{hn}` has a different number of constructors"
                        ));
                    }
                    let mut arms = String::new();
                    for (i, ((cname, cfields), (hname, hfields))) in
                        ctors.iter().zip(hctors).enumerate()
                    {
                        if cname != hname || cfields.len() != hfields.len() {
                            return Err(format!(
                                "enum `{hn}` constructor `{hname}` does not fit `{cname}`"
                            ));
                        }
                        let (mut pats, mut vals) = (Vec::new(), Vec::new());
                        for (c, hf) in cfields.iter().zip(hfields) {
                            let var = hc.fresh("y");
                            pats.push(format!("{}: {var}", hf.name));
                            vals.push(from_host(c, &hf.ty, &var, hc)?);
                        }
                        let _ = write!(
                            arms,
                            "{path}::{hname} {{ {} }} => V::Con(\"{name}\", {i}, \"{cname}\", vec![{}]), ",
                            pats.join(", "),
                            vals.join(", ")
                        );
                    }
                    Ok(format!("match {expr} {{ {arms}}}"))
                }
            }
        }
        (Ty::Opt(c), HostTy::Opt(hh)) => {
            let x = hc.fresh("x");
            let inner = from_host(c, hh, &x, hc)?;
            Ok(format!(
                "match {expr} {{ None => V::Opt(None), Some({x}) => V::Opt(Some(Box::new({inner}))) }}"
            ))
        }
        (Ty::List(c), HostTy::List(hh)) => {
            let x = hc.fresh("x");
            let inner = from_host(c, hh, &x, hc)?;
            Ok(format!(
                "V::List(({expr}).into_iter().map(|{x}| {inner}).collect())"
            ))
        }
        _ => Err(format!(
            "host type {h:?} does not fit the Warrant type {t:?}"
        )),
    }
}

/// The adapter of an operation whose signature mentions a tuple, record or
/// variant (VER04j sections 4.6 and 4.8).
///
/// ```text
/// fn op_decode(_w, args: &[V], fault) -> V {
///     let fault = fault_for("decode", fault);
///     let p0 = args[0].bytes();                  // bytes  -> &[u8]
///     let p1 = host::<usize>(args[1].int());     // Nat    -> usize, or Unreachable
///     let v = match contained(|| decode(p0, p1)) {          // panic -> Err(CASE)
///         Some(r) => V::Ok(Box::new({ let t = r; V::Tup(vec![..t.0.., ..t.1..]) })),
///         None => V::Err("TRUNCATED".into()),
///     };
///     match fault { Fault::OffByOneConsumed => fault_off_by_one_consumed(v), _ => v }
/// }
/// ```
///
/// An export that returns a host `Result` is bound with `errors=` and its error
/// variants are mapped to Warrant cases instead.  Every fault of the binding is
/// a rewrite of the final value and is checked, at generation, to apply to the
/// declared result type (W0701 otherwise).
#[derive(Clone, Copy)]
enum RecordChange {
    Bool,
    Numeric,
    Variant,
}

fn supported_predecessor_payload(t: &Ty, depth: usize) -> bool {
    if depth > 64 {
        return false;
    }
    match t {
        Ty::Bool | Ty::Fx(_) | Ty::FxEdge(_) => true,
        Ty::Data {
            ctors,
            record: false,
            ..
        } if !ctors.is_empty() => ctors.iter().all(|(_, fields)| {
            fields
                .iter()
                .all(|field| supported_predecessor_payload(field, depth + 1))
        }),
        _ => false,
    }
}

fn first_value_expr(t: &Ty, depth: usize) -> Option<String> {
    if depth > 64 {
        return None;
    }
    Some(match t {
        Ty::Bool => "V::Bool(false)".to_string(),
        Ty::Fx(f) | Ty::FxEdge(f) => format!("V::Fixed(F::{}, F::{}.min())", f.name(), f.name()),
        Ty::Data {
            name,
            ctors,
            record: false,
        } if !ctors.is_empty() => {
            let (ctor, fields) = &ctors[0];
            let args = fields
                .iter()
                .map(|f| first_value_expr(f, depth + 1))
                .collect::<Option<Vec<_>>>()?;
            format!(
                "V::Con(\"{name}\", 0, \"{ctor}\", vec![{}])",
                args.join(", ")
            )
        }
        _ => return None,
    })
}

fn has_predecessor_values(t: &Ty) -> bool {
    matches!(t, Ty::Data { record: false, ctors, .. } if ctors.len() >= 2)
        && supported_predecessor_payload(t, 0)
}

fn predecessor_values(t: &Ty) -> Option<Vec<String>> {
    let Ty::Data {
        name,
        ctors,
        record: false,
    } = t
    else {
        return None;
    };
    if !has_predecessor_values(t) {
        return None;
    }
    ctors
        .iter()
        .enumerate()
        .map(|(i, (ctor, fields))| {
            let args = fields
                .iter()
                .map(|f| first_value_expr(f, 0))
                .collect::<Option<Vec<_>>>()?;
            Some(format!(
                "V::Con(\"{name}\", {i}, \"{ctor}\", vec![{}])",
                args.join(", ")
            ))
        })
        .collect()
}

fn fault_source_values(t: &Ty) -> String {
    predecessor_values(t).unwrap_or_default().join(", ")
}

fn record_change(t: &Ty) -> Option<(usize, RecordChange, Option<&Ty>)> {
    let Ty::Data {
        ctors,
        record: true,
        ..
    } = t
    else {
        return None;
    };
    let [(_, fields)] = ctors.as_slice() else {
        return None;
    };
    for (i, field) in fields.iter().enumerate() {
        if matches!(field, Ty::Bool) {
            return Some((i, RecordChange::Bool, None));
        }
        if is_numeric(field) {
            return Some((i, RecordChange::Numeric, None));
        }
        if matches!(field, Ty::Data { record: false, ctors, .. } if ctors.len() >= 2) {
            return has_predecessor_values(field).then_some((
                i,
                RecordChange::Variant,
                Some(field),
            ));
        }
    }
    None
}

fn drop_state_update_applies(checked_op: Option<&CheckedOp>) -> bool {
    checked_op.is_some_and(|checked| {
        matches!((&checked.return_type, checked.params.first()),
        (CheckedType::Tuple(cs), Some((_, first))) if cs.len() == 2 && first == &cs[1])
    })
}

#[derive(Clone, Copy)]
struct CompositeTypeContext<'file, 'context> {
    env: &'context TyEnv<'file>,
    checked_op: Option<&'context CheckedOp>,
}

struct CompositeMetadata {
    ptys: Vec<Ty>,
    hargs: Vec<HostTy>,
    full: Ty,
    payload: Ty,
    cases: Vec<String>,
    is_result: bool,
    hret: HostTy,
    core: Ty,
}

fn composite_metadata<'file, 'context>(
    op: &OpDecl<'file>,
    types: CompositeTypeContext<'file, 'context>,
    faults: &[String],
    options: &EvidenceOptions,
    limit: Option<usize>,
) -> Result<CompositeMetadata, CodegenError> {
    let CompositeTypeContext { env, checked_op } = types;
    let n = op.name;
    let bad = |m: String| unsupported(format!("operation `{n}`: {m}"), op.span);
    // A `fresh` result is satisfied by construction here: a host `Vec<u8>` or
    // `Result<Vec<u8>, _>` is owned and cannot alias the input (WX-H, the
    // section 6.2 example is `fresh`).
    if !op.static_params.is_empty() {
        return Err(bad(
            "static widths are not supported on a composite operation".into(),
        ));
    }
    let host = options.hosts.ops.get(n);
    if options.arg_types.contains_key(n) && host.and_then(|h| h.args.as_ref()).is_none() {
        return Err(bad("an args= entry is not a host type".into()));
    }
    let ptys: Vec<Ty> = op
        .params
        .iter()
        .map(|p| ty_of_op_param(p, true, env))
        .collect::<Result<_, _>>()?;
    let hargs: Vec<HostTy> = match host.and_then(|h| h.args.clone()) {
        Some(a) if a.len() == ptys.len() => a,
        Some(a) => {
            return Err(bad(format!(
                "args= has {} entries for {} parameters",
                a.len(),
                ptys.len()
            )));
        }
        None => ptys
            .iter()
            .map(default_host)
            .collect::<Result<_, _>>()
            .map_err(bad)?,
    };
    let full = ty_of_type(&op.return_type, env, true, op.span, 0)?;
    let (payload, cases, is_result) = match &full {
        Ty::Res(t, cases, _) => ((**t).clone(), cases.clone(), true),
        other => (other.clone(), Vec::new(), false),
    };
    let hret = match host.and_then(|h| h.ret.clone()) {
        Some(r) => r,
        None => default_host(&payload).map_err(bad)?,
    };
    // Which faults make sense for this result (checked, never silently inert).
    // A fault rewrites the composite *inside* an `Ok` or a `Some`.
    let core = match &payload {
        Ty::Opt(t) => (**t).clone(),
        other => other.clone(),
    };
    for f in faults {
        let ok = match f.as_str() {
            "tuple0-wrong-ctor" => {
                matches!(&full, Ty::Tuple(cs) if cs.len() == 2 && has_predecessor_values(&cs[0]))
            }
            "tuple1-wrong-ctor" => {
                matches!(&full, Ty::Tuple(cs) if cs.len() == 2 && has_predecessor_values(&cs[1]))
            }
            "tuple1-field-zero" | "tuple1-field-flip" => {
                matches!(&full, Ty::Tuple(cs) if cs.len() == 2 && matches!(&cs[1], Ty::Data { record: true, ctors, .. } if ctors.len() == 1 && ctors[0].1.iter().any(is_numeric)))
            }
            "tuple1-bool-field-flip" => {
                matches!(&full, Ty::Tuple(cs) if cs.len() == 2 && matches!(&cs[1], Ty::Data { record: true, ctors, .. } if ctors.len() == 1 && ctors[0].1.iter().any(|t| matches!(t, Ty::Bool))))
            }
            "tuple1-field-flip-last" => tuple1_last_numeric_eligible(&full),
            "record-change" => record_change(&full).is_some(),
            "tuple1-record-change" => {
                matches!(&full, Ty::Tuple(cs) if cs.len() == 2 && record_change(&cs[1]).is_some())
            }
            "drop-state-update" => drop_state_update_applies(checked_op),
            "drop-consumed" | "off-by-one-consumed" => {
                matches!(&core, Ty::Tuple(cs) if cs.len() >= 2 && is_numeric(&cs[1]))
            }
            "swap-components" => {
                matches!(&core, Ty::Tuple(cs) if cs.len() >= 2 && cs.iter().all(|c| *c == cs[0]))
            }
            "field-zero" | "field-flip" => matches!(&core, Ty::Data { ctors, .. }
                if ctors.len() == 1 && ctors[0].1.iter().any(is_numeric)),
            "bool-field-flip" => bool_field_flip_applies(&full),
            "bytes-field-flip" => bytes_field_flip_applies(&core),
            // VOS-039c: the last numeric field is a different field from the
            // first only when there are two, so a record with one numeric
            // field is refused (it would duplicate `field-flip`).
            "field-flip-last" => matches!(&core, Ty::Data { ctors, .. }
                if ctors.len() == 1 && ctors[0].1.iter().filter(|t| is_numeric(t)).count() >= 2),
            "wrong-ctor" => matches!(&core, Ty::Data { ctors, .. } if ctors.len() >= 2),
            "ok-as-err" => {
                is_result && matches!(&core, Ty::Tuple(_) | Ty::Data { .. }) && !cases.is_empty()
            }
            "missing-error" => is_result,
            // WX-H: the limit faults rewrite the one numeric parameter the
            // operation's `output` bound mentions.
            // WX-FAULT1: `flip-result-bit` also applies to a fixed-width
            // integer result (`Bytes -> U32`, a checksum or hash).
            "flip-result-bit" => {
                matches!(&core, Ty::Bytes | Ty::BytesN(_) | Ty::Fx(_) | Ty::FxEdge(_))
            }
            "drop-last-result-byte" => matches!(&core, Ty::Bytes | Ty::BytesN(_)),
            "ignore-limit" | "off-by-one-limit" | "limit-after-alloc" => limit.is_some(),
            "truncate-silently" => {
                limit.is_some() && is_result && payload == Ty::Bytes && ptys.contains(&Ty::Bytes)
            }
            _ => {
                return Err(bad(format!(
                    "fault `{f}` is not a composite-operation fault"
                )));
            }
        };
        if !ok {
            return Err(bad(format!(
                "fault `{f}` does not apply to the result type of the operation"
            )));
        }
    }
    if limit.is_some_and(|index| !matches!(hargs.get(index), Some(HostTy::Int(_)))) {
        return Err(bad("the limit parameter needs an integer host type".into()));
    }
    Ok(CompositeMetadata {
        ptys,
        hargs,
        full,
        payload,
        cases,
        is_result,
        hret,
        core,
    })
}

fn composite_adapter<'file, 'context>(
    op: &OpDecl<'file>,
    types: CompositeTypeContext<'file, 'context>,
    export: &str,
    err_case: Option<&str>,
    faults: &[String],
    options: &EvidenceOptions,
    limit: Option<usize>,
) -> Result<String, CodegenError> {
    let CompositeMetadata {
        ptys,
        hargs,
        full,
        payload,
        cases,
        is_result,
        hret,
        core,
    } = composite_metadata(op, types, faults, options, limit)?;
    let env = types.env;
    let n = op.name;
    let bad = |m: String| unsupported(format!("operation `{n}`: {m}"), op.span);
    let host = options.hosts.ops.get(n);
    let mut hc = HostCx {
        op: n.to_string(),
        spec: &options.hosts,
        fields: &env.fields,
        ctr: 0,
    };
    let mut s = String::new();
    let _ = writeln!(s, "#[allow(unused_variables, unused_mut)]");
    let _ = writeln!(s, "fn op_{n}(_w: &[u64], args: &[V], fault: Fault) -> V {{");
    let _ = writeln!(s, "    let fault = fault_for(\"{n}\", fault);");
    for (i, (t, h)) in ptys.iter().zip(&hargs).enumerate() {
        let v = to_host(t, h, &format!("args[{i}]"), true, &mut hc).map_err(bad)?;
        let _ = writeln!(s, "    let p{i} = {v};");
    }
    if let Some(l) = limit {
        let HostTy::Int(rt) = &hargs[l] else {
            return Err(bad("the limit parameter needs an integer host type".into()));
        };
        let mut arms = String::new();
        if faults.iter().any(|f| f == "ignore-limit") {
            let _ = write!(arms, "Fault::IgnoreLimit => {rt}::MAX, ");
        }
        if faults.iter().any(|f| f == "off-by-one-limit") {
            let _ = write!(arms, "Fault::OffByOneLimit => p{l}.saturating_add(1), ");
        }
        if !arms.is_empty() {
            let _ = writeln!(s, "    let p{l} = match fault {{ {arms}_ => p{l} }};");
        }
        if faults.iter().any(|f| f == "limit-after-alloc") {
            let _ = writeln!(
                s,
                "    let hog = (fault == Fault::LimitAfterAlloc).then(|| obs_scope(|| vec![0u8; p{l} as usize]));"
            );
        }
    }
    let arglist: Vec<String> = (0..ptys.len()).map(|i| format!("p{i}")).collect();
    let call = format!("{export}({})", arglist.join(", "));
    let minimal = format!("domain_take({}, 1).remove(0)", payload.rust());
    if !is_result {
        let v = from_host(&payload, &hret, &call, &mut hc).map_err(bad)?;
        let _ = writeln!(s, "    let v: V = {v};");
    } else if let Some(case) = host.and_then(|h| h.err_any.as_deref()) {
        // WX-N `err_any=CASE`: the export returns `Result<T, E>` for an opaque
        // `E` (`&'static str`, `()`); every `Err(_)` is one Warrant case.
        if !cases.contains(&case.to_string())
            && !env_cases_of(&op.return_type, env).contains(&case.to_string())
        {
            return Err(bad(format!(
                "err_any= names `{case}`, which is not an error case"
            )));
        }
        // Soundness: `Err(_)` carries no information about WHICH error the
        // export returned, so it can only stand for a type with one case.
        // With two or more, an export that returns the wrong error would still
        // map to `CASE` and a claim `f(..) == Err(CASE)` would pass vacuously.
        let declared = env_cases_of(&op.return_type, env);
        let n_cases = if declared.is_empty() {
            cases.len()
        } else {
            declared.len()
        };
        if n_cases != 1 {
            return Err(CodegenError {
                code: DiagnosticCode::W0704,
                kind: CodegenErrorKind::MissingBinding(format!(
                    "err_any= is incompatible with `{n}`: its error type has {n_cases} cases, \
                     and err_any= needs exactly one (an opaque Err(_) cannot say which case; \
                     use errors= to map each host error variant)"
                )),
                span: op.span,
            });
        }
        let ok = from_host(&payload, &hret, "r", &mut hc).map_err(bad)?;
        let _ = writeln!(s, "    let v: V = match {call} {{");
        let _ = writeln!(s, "        Ok(r) => V::Ok(Box::new({ok})),");
        if faults.iter().any(|f| f == "missing-error") {
            let _ = writeln!(
                s,
                "        Err(_) if fault == Fault::MissingError => V::Ok(Box::new({minimal})),"
            );
        }
        let _ = writeln!(s, "        Err(_) => V::Err(\"{case}\".into()),\n    }};");
    } else if let Some(he) = host.and_then(|h| h.errors.as_ref()) {
        let decl_cases = env_cases_of(&op.return_type, env);
        for (_, case) in &he.map {
            if !cases.contains(case) && !decl_cases.contains(case) {
                return Err(bad(format!(
                    "errors= names `{case}`, which is not an error case"
                )));
            }
        }
        let ok = from_host(&payload, &hret, "r", &mut hc).map_err(bad)?;
        let _ = writeln!(s, "    let v: V = match {call} {{");
        let _ = writeln!(s, "        Ok(r) => V::Ok(Box::new({ok})),");
        if faults.iter().any(|f| f == "missing-error") {
            let _ = writeln!(
                s,
                "        Err(_) if fault == Fault::MissingError => V::Ok(Box::new({minimal})),"
            );
        }
        let _ = writeln!(s, "        Err(e) => match e {{");
        for (variant, case) in &he.map {
            let _ = writeln!(
                s,
                "            {}::{variant} {{ .. }} => V::Err(\"{case}\".into()),",
                he.path
            );
        }
        let _ = writeln!(
            s,
            "            #[allow(unreachable_patterns)]\n            _ => panic!(\"unmapped host error\"),\n        }},\n    }};"
        );
    } else {
        let case = err_case.ok_or_else(|| CodegenError {
            code: DiagnosticCode::W0704,
            kind: CodegenErrorKind::MissingBinding(format!(
                "binding for `{n}` has neither error normalization nor errors="
            )),
            span: op.span,
        })?;
        let ok = from_host(&payload, &hret, "r", &mut hc).map_err(bad)?;
        let _ = writeln!(s, "    let v: V = match contained(|| {call}) {{");
        let _ = writeln!(s, "        Some(r) => V::Ok(Box::new({ok})),");
        if faults.iter().any(|f| f == "missing-error") {
            let _ = writeln!(
                s,
                "        None if fault == Fault::MissingError => V::Ok(Box::new({minimal})),"
            );
        }
        let _ = writeln!(s, "        None => V::Err(\"{case}\".into()),\n    }};");
    }
    if limit.is_some() && faults.iter().any(|f| f == "limit-after-alloc") {
        // The hog must live across the call (and not be optimised away).
        s.push_str("    std::hint::black_box(&hog);\n");
    }
    let mut arms = String::new();
    for f in faults {
        let rhs = match f.as_str() {
            "flip-result-bit" => "fault_flip_result_bit(v)".to_string(),
            "drop-last-result-byte" => "fault_drop_last_result_byte(v)".to_string(),
            "truncate-silently" => {
                let b = ptys.iter().position(|t| *t == Ty::Bytes).unwrap_or(0);
                let l = limit.unwrap_or(0);
                format!("fault_truncate_silently(v, args[{b}].bytes(), args[{l}].int())")
            }
            "drop-consumed" => "fault_drop_consumed(v)".to_string(),
            "swap-components" => "fault_swap_components(v)".to_string(),
            "field-zero" => "fault_field_zero(v)".to_string(),
            "field-flip" => "fault_field_flip(v)".to_string(),
            "bool-field-flip" => "fault_bool_field_flip(v)".to_string(),
            "bytes-field-flip" => "fault_bytes_field_flip(v)".to_string(),
            "field-flip-last" => "fault_field_flip_last(v)".to_string(),
            "off-by-one-consumed" => "fault_off_by_one_consumed(v)".to_string(),
            "wrong-ctor" => format!("fault_wrong_ctor(v, {})", core.rust()),
            "tuple0-wrong-ctor" | "tuple1-wrong-ctor" => {
                let i = if f == "tuple0-wrong-ctor" { 0 } else { 1 };
                let Ty::Tuple(cs) = &full else {
                    unreachable!("validated tuple fault")
                };
                format!(
                    "fault_tuple_wrong_ctor(v, {i}, &[{}])",
                    fault_source_values(&cs[i])
                )
            }
            "tuple1-field-zero" => "fault_tuple_component(v, 1, fault_field_zero)".to_string(),
            "tuple1-field-flip" => "fault_tuple_component(v, 1, fault_field_flip)".to_string(),
            "tuple1-bool-field-flip" => "fault_tuple_bool_field_flip(v)".to_string(),
            "tuple1-field-flip-last" => {
                "fault_tuple_component(v, 1, fault_field_flip_last)".to_string()
            }
            "drop-state-update" => "fault_drop_state_update(v, args[0].clone())".to_string(),
            "record-change" | "tuple1-record-change" => {
                let (t, component) = if f == "record-change" {
                    (&full, "None")
                } else {
                    let Ty::Tuple(cs) = &full else {
                        unreachable!("validated tuple fault")
                    };
                    (&cs[1], "Some(1)")
                };
                let (field, mode, variant) =
                    record_change(t).expect("validated record-change shape");
                let values = variant.and_then(predecessor_values).unwrap_or_default();
                let mode = match mode {
                    RecordChange::Bool => 0,
                    RecordChange::Numeric => 1,
                    RecordChange::Variant => 2,
                };
                format!(
                    "fault_record_change(v, {component}, {field}, {mode}, &[{}])",
                    values.join(", ")
                )
            }
            "ok-as-err" => format!("fault_ok_as_err(v, \"{}\")", cases[0]),
            _ => continue,
        };
        let variant = fault_variant(f).expect("registered fault");
        let _ = writeln!(arms, "        Fault::{variant} => {rhs},");
    }
    if arms.is_empty() {
        s.push_str("    v\n}\n\n");
    } else {
        let _ = write!(
            s,
            "    match fault {{\n{arms}        _ => v,\n    }}\n}}\n\n"
        );
    }
    Ok(s)
}

/// WX-FAULT1: whether the composite result of `op`, inside any `Result` or
/// `Option`, is a fixed-width integer.  Only then does the generated
/// `fault_flip_result_bit` need its `V::Fixed` arm, so every other harness stays
/// byte-identical.
fn flips_fixed_result(op: &OpDecl<'_>, env: &TyEnv<'_>) -> bool {
    let Ok(full) = ty_of_type(&op.return_type, env, true, op.span, 0) else {
        return false;
    };
    let payload = match full {
        Ty::Res(t, _, _) => *t,
        other => other,
    };
    let core = match payload {
        Ty::Opt(t) => *t,
        other => other,
    };
    matches!(core, Ty::Fx(_) | Ty::FxEdge(_))
}

/// The declared error cases of the `Result` return type of an operation.
fn env_cases_of(t: &TypeExpr<'_>, env: &TyEnv<'_>) -> Vec<String> {
    match t {
        TypeExpr::Result { err_name, .. } => env
            .errors
            .get(err_name)
            .map(|v| v.iter().map(|c| c.to_string()).collect())
            .unwrap_or_default(),
        TypeExpr::Bytes { .. }
        | TypeExpr::List { .. }
        | TypeExpr::Option { .. }
        | TypeExpr::Named { .. }
        | TypeExpr::Tuple { .. }
        | TypeExpr::Bits { .. } => Vec::new(),
    }
}

/// Does the document need the WX-A part of the prelude (composite values,
/// patterns, composite domains)?  Only a v1 document that declares a record or
/// variant, writes a tuple, a projection or a `match`, or quantifies over an
/// `Option`/`Result`/`List`/composite binder.  Every other v1 document keeps
/// the WX-B/WX-C output byte for byte.
fn uses_composites<'a>(file: &WarrantFile<'a>, env: &TyEnv<'a>) -> bool {
    fn non_scalar<'a>(t: &TypeExpr<'a>, env: &TyEnv<'a>, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        match t {
            TypeExpr::Tuple { .. }
            | TypeExpr::Option { .. }
            | TypeExpr::Result { .. }
            | TypeExpr::List { .. } => true,
            TypeExpr::Named { name, .. } => {
                env.records.contains_key(name)
                    || env.variants.contains_key(name)
                    || env
                        .aliases
                        .get(name)
                        .is_some_and(|a| non_scalar(a, env, depth + 1))
            }
            TypeExpr::Bytes { .. } | TypeExpr::Bits { .. } => false,
        }
    }
    fn walk<'a>(e: &Expression<'a>, env: &TyEnv<'a>) -> bool {
        match e {
            Expression::Tuple { .. } | Expression::Project { .. } | Expression::Match { .. } => {
                true
            }
            Expression::Quantified { binders, body, .. } => {
                binders.iter().any(|b| non_scalar(&b.param_type, env, 0)) || walk(body, env)
            }
            Expression::Binary { left, right, .. } => walk(left, env) || walk(right, env),
            Expression::Unary { operand, .. } => walk(operand, env),
            Expression::Grouped { inner, .. } => walk(inner, env),
            Expression::Conditional {
                condition,
                then_branch,
                else_branch,
                ..
            } => walk(condition, env) || walk(then_branch, env) || walk(else_branch, env),
            Expression::Reference { args, .. } => {
                args.iter().flat_map(|l| l.iter()).any(|a| walk(a, env))
            }
            // A list literal needs `V::List`, so it is a composite use even
            // when its elements are scalar (`[true]` in an otherwise
            // scalar document must still get the composite prelude).
            Expression::List { .. } => true,
            Expression::Literal { .. } => false,
        }
    }
    file.declarations.iter().any(|d| match d {
        Declaration::Record(_) | Declaration::Variant(_) => true,
        Declaration::Model(m) => {
            m.params.iter().any(|p| env.has_composite(&p.param_type, 0))
                || env.has_composite(&m.target_type, 0)
                || m.body.as_ref().is_some_and(|b| walk(b, env))
        }
        Declaration::Op(o) => {
            o.params.iter().any(|p| env.has_composite(&p.param_type, 0))
                || env.has_composite(&o.return_type, 0)
        }
        Declaration::Example(ex) => walk(&ex.body, env),
        Declaration::Claim(c) => walk(&c.body, env),
        _ => false,
    })
}

// ---------------------------------------------------------------------------
// WX-H helpers
// ---------------------------------------------------------------------------

/// VOS-D063 (VER04j section 14.3 item 54): wrap every call of `export` in the
/// adapter text `adapter` in `obs_call!(..)`, so the allocation window covers
/// the export and the drop of its result and nothing else (not the marshalling
/// of its arguments or of its result; see `ObsHold` in the prelude).
///
/// A call is the identifier `export` (with any `path::` before it) directly
/// followed by `(`.  EVERY occurrence of the identifier outside a string literal
/// must be such a call: a method call `.export(`, a turbofish `export::<T>(`, a
/// bare reference or a call that cannot be wrapped would leave an unobserved
/// export call, so the function returns `None` (generation fails).  `None` also
/// when there is no call at all.  The identifier must not continue a longer one
/// (`op_<n>`, `<export>_x`).
///
/// ```text
///   let v: V = match vos_ghost_insert_out(p0, p1) { .. };
///   let v: V = match obs_call!(vos_ghost_insert_out(p0, p1)) { .. };
/// ```
fn scope_export_calls(adapter: &str, export: &str) -> Option<String> {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // Byte ranges of string literals (their text is not code).
    let mut strings: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<usize> = None;
    let mut escaped = false;
    for (i, c) in adapter.char_indices() {
        match open {
            None if c == '"' => open = Some(i),
            Some(from) if !escaped && c == '"' => {
                strings.push((from, i));
                open = None;
            }
            _ => {}
        }
        escaped = open.is_some() && !escaped && c == '\\';
    }
    let in_string = |at: usize| strings.iter().any(|&(a, b)| at > a && at < b);
    let mut out = String::with_capacity(adapter.len() + 64);
    let mut rest = 0; // bytes of `adapter` already copied into `out`
    let mut from = 0; // where to look for the next occurrence
    let mut calls = 0;
    while let Some(off) = adapter[from..].find(export) {
        let at = from + off;
        let end = at + export.len();
        from = end;
        let before = adapter[..at].chars().next_back();
        let after = adapter[end..].chars().next();
        if before.is_some_and(is_ident) || after.is_some_and(is_ident) || in_string(at) {
            continue; // part of a longer identifier, or text
        }
        // A method call, a turbofish or a bare reference: not wrappable.
        if before == Some('.') || after != Some('(') {
            return None;
        }
        // Include a `crate::path::` prefix in the wrapped expression.
        let mut start = at;
        while let Some(c) = adapter[..start].chars().next_back() {
            if is_ident(c) || c == ':' {
                start -= c.len_utf8();
            } else {
                break;
            }
        }
        // The matching close parenthesis (the generated arguments contain no
        // string or character literal with a parenthesis).
        let mut depth = 0usize;
        let mut close = None;
        for (i, c) in adapter[end..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(end + i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close?;
        if start < rest {
            continue; // inside a call already wrapped
        }
        out.push_str(&adapter[rest..start]);
        out.push_str("obs_call!(");
        out.push_str(&adapter[start..close]);
        out.push(')');
        rest = close;
        from = close;
        calls += 1;
    }
    if calls == 0 {
        return None;
    }
    out.push_str(&adapter[rest..]);
    Some(out)
}

/// The limit parameter of an operation's `output` row: the one unsigned numeric
/// parameter (`U16`, `U32`, `U64` or `Nat`) the bound mentions.  `Ok(None)` when
/// it mentions none or several, in which case the limit faults are refused.
fn limit_param<'a>(
    op: &OpDecl<'a>,
    output: &Expression<'a>,
    v1: bool,
    env: &TyEnv<'a>,
) -> Result<Option<usize>, CodegenError> {
    let names: HashSet<&str> = op.params.iter().map(|p| p.name).collect();
    let mut seen = BTreeSet::new();
    output.mentioned_names(&names, &mut seen);
    let mut found = None;
    let mut count = 0;
    for (i, p) in op.params.iter().enumerate() {
        if !seen.contains(p.name) {
            continue;
        }
        let numeric = match ty_of(p, v1, env) {
            Ok(Ty::Fx(f)) => !f.signed() && f.bits() >= 16,
            Ok(Ty::Nat) => true,
            _ => false,
        };
        if numeric {
            count += 1;
            found = Some(i);
        }
    }
    Ok(if count == 1 { found } else { None })
}

// ---------------------------------------------------------------------------
// The generator
// ---------------------------------------------------------------------------

/// The verified `vectors` tables of a document and where the generated harness
/// finds their checked-in copies (VER04j section 5.3 item 1).
///
/// ```text
/// <package>/tests/generated/warrant_evidence.rs        the harness
/// <package>/tests/generated/tables/<name>.tfv          dir = "tests/generated/tables"
/// ```
#[derive(Clone, Copy, Debug)]
pub struct TableSet<'t> {
    /// The copies' directory, relative to the package root; it obeys the path
    /// rules of a table source (so it can be embedded in a string literal).
    pub dir: &'t str,
    /// Tables returned by [`load_document_tables`], one per `vectors` declaration.
    pub tables: &'t [LoadedTable],
}

impl TableSet<'_> {
    /// No tables: valid only for a document that declares none.
    pub const NONE: TableSet<'static> = TableSet {
        dir: "tests/generated/tables",
        tables: &[],
    };

    /// The files the driver must write (or, with `--check`, compare): the
    /// package-relative path of each copy and its exact bytes.
    pub fn files(&self) -> Vec<(String, &[u8])> {
        self.tables
            .iter()
            .map(|t| (format!("{}/{}.tfv", self.dir, t.name), t.bytes.as_slice()))
            .collect()
    }
}

/// Evidence lane represented by one generated suite registration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistrationCredit {
    /// A positive example, subject claim tier, or vectors-table test.
    Subject,
    /// A model-only lemma suite; it is not subject strength or claim coverage.
    ModelLemma,
    /// A sabotage/negative-control execution; never positive evidence.
    NegativeControl,
    /// A WX-F driver diagnostic row; it does not prove operation behavior.
    DriverDiagnostic,
}

/// Metadata for one actual `reg(&mut suite, Meta, ...)` call in emitted order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedRegistration {
    /// Exact identifier written to the test manifest.
    id: String,
    /// Exact manifest kind (`example`, `exhaustive`, `negctl`, and so on).
    kind: &'static str,
    /// Exact claim label (empty for non-claim rows).
    claim: String,
    /// Exact primary operation attribution (empty for operation-free lemmas).
    op: String,
    /// Index into `EvidenceRegistrationPlan::source_call_sets`.
    call_set: u32,
    /// Index into `EvidenceRegistrationPlan::telemetry_call_sets`.
    telemetry_set: u32,
    /// Whether the row is positive subject evidence or a noncrediting lane.
    credit: RegistrationCredit,
    /// Suite target for a negative control (`example`, `property`, etc.).
    control_target: Option<String>,
    /// Fault name for a negative-control row or driver diagnostic obligation.
    fault: Option<String>,
}

impl PlannedRegistration {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn kind(&self) -> &str {
        self.kind
    }
    pub fn claim(&self) -> &str {
        &self.claim
    }
    pub fn op(&self) -> &str {
        &self.op
    }
    pub fn credit(&self) -> RegistrationCredit {
        self.credit
    }
    pub fn control_target(&self) -> Option<&str> {
        self.control_target.as_deref()
    }
    pub fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }
}

/// Complete deterministic registration list for a checked Warrant document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceRegistrationPlan {
    /// Operation names in Warrant declaration order. Registration call vectors
    /// index this table to avoid cloning names for every edge.
    operation_names: Vec<String>,
    /// Interned complete applied-call sets. Each set contains operation-name
    /// indices in source traversal order, with duplicate names removed.
    source_call_sets: Vec<Arc<[u32]>>,
    /// Interned telemetry subsets, ordered by Warrant operation declaration.
    telemetry_call_sets: Vec<Arc<[u32]>>,
    /// Every generated suite row, in the producer's actual registration order.
    registrations: Vec<PlannedRegistration>,
    /// Source-derived role identities. `None` means the checked bindings have
    /// no role declarations; raw source context is still validated in that case.
    state_role_plan: Option<crate::evidence::state_roles::CheckedStateRolePlan>,
    /// Deterministically charged planner work; this is resource accounting,
    /// not evidence about execution or assurance strength.
    work_units: usize,
}

impl EvidenceRegistrationPlan {
    pub fn operation_names(&self) -> &[String] {
        &self.operation_names
    }
    pub fn registrations(&self) -> &[PlannedRegistration] {
        &self.registrations
    }
    pub fn state_role_plan(&self) -> Option<&crate::evidence::state_roles::CheckedStateRolePlan> {
        self.state_role_plan.as_ref()
    }
    pub fn work_units(&self) -> usize {
        self.work_units
    }

    /// Resolve one registration's complete source-call set.
    pub fn source_calls(&self, row: &PlannedRegistration) -> Option<&[u32]> {
        self.source_call_sets
            .get(row.call_set as usize)
            .map(AsRef::as_ref)
    }

    /// Resolve one registration's declaration-ordered telemetry subset.
    pub fn telemetry_ops(&self, row: &PlannedRegistration) -> Option<&[u32]> {
        self.telemetry_call_sets
            .get(row.telemetry_set as usize)
            .map(AsRef::as_ref)
    }
}

struct RegistrationPlanCursor<'a> {
    plan: &'a EvidenceRegistrationPlan,
    index: usize,
}

struct RegistrationExpectation<'a> {
    kind: &'a str,
    id: &'a str,
    claim: &'a str,
    op: &'a str,
    target: Option<&'a str>,
    fault: Option<&'a str>,
    span: (usize, usize),
}

impl<'a> RegistrationPlanCursor<'a> {
    fn new(plan: &'a EvidenceRegistrationPlan) -> Self {
        Self { plan, index: 0 }
    }

    fn take(
        &mut self,
        expected: RegistrationExpectation<'_>,
    ) -> Result<&'a PlannedRegistration, CodegenError> {
        let Some(row) = self.plan.registrations.get(self.index) else {
            return Err(unsupported(
                "generated suite has more rows than the registration plan",
                expected.span,
            ));
        };
        if row.kind != expected.kind
            || row.id != expected.id
            || row.claim != expected.claim
            || row.op != expected.op
            || row.control_target.as_deref() != expected.target
            || row.fault.as_deref() != expected.fault
        {
            return Err(unsupported(
                format!(
                    "generated registration row {} disagrees with the checked plan",
                    self.index
                ),
                expected.span,
            ));
        }
        self.index += 1;
        Ok(row)
    }

    fn finish(&self, span: (usize, usize)) -> Result<(), CodegenError> {
        if self.index != self.plan.registrations.len() {
            return Err(unsupported(
                "generated suite has fewer rows than the registration plan",
                span,
            ));
        }
        Ok(())
    }
}

fn telemetry_ops_literal(
    plan: &EvidenceRegistrationPlan,
    row: &PlannedRegistration,
) -> Result<String, CodegenError> {
    let mut names = Vec::new();
    let telemetry_ops = plan.telemetry_ops(row).ok_or_else(|| {
        registration_plan_error("telemetry call-set id is outside the plan", (0, 0))
    })?;
    names.try_reserve(telemetry_ops.len()).map_err(|_| {
        registration_plan_error("unable to reserve telemetry operation names", (0, 0))
    })?;
    for index in telemetry_ops {
        let Some(name) = plan.operation_names.get(*index as usize) else {
            return Err(registration_plan_error(
                "telemetry operation index is outside the operation-name table",
                (0, 0),
            ));
        };
        names.push(format!("{name:?}"));
    }
    Ok(format!("&[{}]", names.join(", ")))
}

fn registration_plan_error(message: impl Into<String>, span: (usize, usize)) -> CodegenError {
    CodegenError {
        code: DiagnosticCode::W0602,
        kind: CodegenErrorKind::UnsupportedTarget(message.into()),
        span,
    }
}

#[derive(Clone, Copy)]
struct RegistrationPlanBudget {
    rows: usize,
    call_edges: usize,
    bytes: usize,
    work_units: usize,
}

impl RegistrationPlanBudget {
    fn charge_work(&mut self, units: usize, span: (usize, usize)) -> Result<(), CodegenError> {
        self.work_units = self
            .work_units
            .checked_add(units)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_WORK_UNITS)
            .ok_or_else(|| {
                registration_plan_error(
                    "registration planning exceeds the deterministic work budget",
                    span,
                )
            })?;
        Ok(())
    }

    fn add_edges(&mut self, edges: usize, span: (usize, usize)) -> Result<(), CodegenError> {
        self.call_edges = self
            .call_edges
            .checked_add(edges)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_CALL_EDGES)
            .ok_or_else(|| {
                registration_plan_error(
                    "registration call edges exceed the planner edge budget",
                    span,
                )
            })?;
        Ok(())
    }

    fn check_edges_add(&self, edges: usize, span: (usize, usize)) -> Result<(), CodegenError> {
        self.call_edges
            .checked_add(edges)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_CALL_EDGES)
            .map(|_| ())
            .ok_or_else(|| {
                registration_plan_error(
                    "registration call edges exceed the planner edge budget",
                    span,
                )
            })
    }

    fn add_row(
        mut self,
        call_edges: usize,
        metadata_bytes: usize,
        span: (usize, usize),
    ) -> Result<Self, CodegenError> {
        self.charge_work(1, span)?;
        let rows = self
            .rows
            .checked_add(1)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_ROWS)
            .ok_or_else(|| {
                registration_plan_error("registration rows exceed the planner row budget", span)
            })?;
        let call_edges = self
            .call_edges
            .checked_add(call_edges)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_CALL_EDGES)
            .ok_or_else(|| {
                registration_plan_error(
                    "registration call edges exceed the planner edge budget",
                    span,
                )
            })?;
        let bytes = self
            .bytes
            .checked_add(metadata_bytes)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_PLAN_BYTES)
            .ok_or_else(|| {
                registration_plan_error(
                    "registration metadata exceeds the planner byte budget",
                    span,
                )
            })?;
        Ok(Self {
            rows,
            call_edges,
            bytes,
            work_units: self.work_units,
        })
    }

    fn check_next_row(&self, span: (usize, usize)) -> Result<(), CodegenError> {
        self.rows
            .checked_add(1)
            .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_ROWS)
            .map(|_| ())
            .ok_or_else(|| {
                registration_plan_error("registration rows exceed the planner row budget", span)
            })
    }
}

#[derive(Default)]
struct RegistrationCallSetPool {
    sets: Vec<Arc<[u32]>>,
    ids: HashMap<Arc<[u32]>, u32>,
}

impl RegistrationCallSetPool {
    fn intern(
        &mut self,
        values: &[u32],
        budget: &mut RegistrationPlanBudget,
        span: (usize, usize),
    ) -> Result<u32, CodegenError> {
        budget.charge_work(values.len(), span)?;
        if let Some(id) = self.ids.get(values) {
            return Ok(*id);
        }
        let id = u32::try_from(self.sets.len())
            .map_err(|_| registration_plan_error("too many interned call sets", span))?;
        budget.add_edges(values.len(), span)?;
        self.sets
            .try_reserve(1)
            .map_err(|_| registration_plan_error("unable to reserve call-set table", span))?;
        self.ids
            .try_reserve(1)
            .map_err(|_| registration_plan_error("unable to reserve call-set index", span))?;
        let mut owned = Vec::new();
        owned
            .try_reserve(values.len())
            .map_err(|_| registration_plan_error("unable to reserve interned call set", span))?;
        owned.extend_from_slice(values);
        let value: Arc<[u32]> = owned.into();
        self.sets.push(Arc::clone(&value));
        self.ids.insert(value, id);
        Ok(id)
    }
}

struct EvidenceRegistrationPlanBuilder {
    plan: EvidenceRegistrationPlan,
    source_pool: RegistrationCallSetPool,
    telemetry_pool: RegistrationCallSetPool,
    seen_ids: HashSet<String>,
    budget: RegistrationPlanBudget,
}

struct RegistrationPlanRow<'a> {
    id: String,
    kind: &'static str,
    claim: String,
    op: String,
    source_calls: &'a [u32],
    telemetry_calls: &'a [u32],
    credit: RegistrationCredit,
    control_target: Option<String>,
    fault: Option<String>,
    span: (usize, usize),
}

struct PlannedExample {
    name: String,
    op: String,
    calls: Vec<u32>,
}

struct PlannedClaim {
    name: String,
    op: String,
    kind: ClaimKind,
    calls: Vec<u32>,
    span: (usize, usize),
}

struct PlannedTable {
    name: String,
    op: String,
    calls: Vec<u32>,
    span: (usize, usize),
}

#[derive(Clone, Copy)]
enum PlannedMemberRef {
    Example(usize),
    Claim(usize),
    Table(usize),
}

fn planned_member_calls<'a>(
    member: PlannedMemberRef,
    examples: &'a [PlannedExample],
    claims: &'a [PlannedClaim],
    tables: &'a [PlannedTable],
) -> &'a [u32] {
    match member {
        PlannedMemberRef::Example(index) => &examples[index].calls,
        PlannedMemberRef::Claim(index) => &claims[index].calls,
        PlannedMemberRef::Table(index) => &tables[index].calls,
    }
}

fn index_control_membership(
    groups: &mut HashMap<(u8, u32), Vec<PlannedMemberRef>>,
    builder: &mut EvidenceRegistrationPlanBuilder,
    target: u8,
    member: PlannedMemberRef,
    calls: &[u32],
    span: (usize, usize),
) -> Result<(), CodegenError> {
    for operation in calls {
        builder.budget.charge_work(1, span)?;
        builder.budget.add_edges(1, span)?;
        let key = (target, *operation);
        if !groups.contains_key(&key) {
            groups.try_reserve(1).map_err(|_| {
                registration_plan_error("unable to reserve control membership map", span)
            })?;
            groups.insert(key, Vec::new());
        }
        let Some(members) = groups.get_mut(&key) else {
            return Err(registration_plan_error(
                "control membership map lost an inserted group",
                span,
            ));
        };
        members
            .try_reserve(1)
            .map_err(|_| registration_plan_error("unable to reserve control member row", span))?;
        members.push(member);
    }
    Ok(())
}

fn telemetry_operation_indices(
    calls: &[u32],
    tracked_ops: &[bool],
    budget: &mut RegistrationPlanBudget,
    span: (usize, usize),
) -> Result<Vec<u32>, CodegenError> {
    budget.charge_work(calls.len(), span)?;
    budget.check_edges_add(calls.len(), span)?;
    let mut indices = Vec::new();
    indices
        .try_reserve(calls.len())
        .map_err(|_| registration_plan_error("unable to reserve telemetry membership", span))?;
    for index in calls {
        if tracked_ops.get(*index as usize).copied().unwrap_or(false) {
            indices.push(*index);
        }
    }
    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

fn operation_call_indices(
    calls: impl IntoIterator<Item = impl AsRef<str>>,
    op_index: &HashMap<&str, u32>,
    budget: &mut RegistrationPlanBudget,
    span: (usize, usize),
) -> Result<Vec<u32>, CodegenError> {
    let mut indices = Vec::new();
    for name in calls {
        budget.charge_work(1, span)?;
        let name = name.as_ref();
        let Some(index) = op_index.get(name).copied() else {
            return Err(unsupported(
                format!("source call names unknown operation `{name}`"),
                span,
            ));
        };
        budget.check_edges_add(1, span)?;
        budget.add_edges(1, span)?;
        indices
            .try_reserve(1)
            .map_err(|_| registration_plan_error("unable to reserve source-call indices", span))?;
        indices.push(index);
    }
    Ok(indices)
}

impl EvidenceRegistrationPlanBuilder {
    fn add(&mut self, row: RegistrationPlanRow<'_>) -> Result<(), CodegenError> {
        let RegistrationPlanRow {
            id,
            kind,
            claim,
            op,
            source_calls,
            telemetry_calls,
            credit,
            control_target,
            fault,
            span,
        } = row;
        self.budget.check_next_row(span)?;
        if self.seen_ids.contains(&id) {
            return Err(unsupported(
                format!("duplicate planned registration identifier `{id}`"),
                span,
            ));
        }
        let row_bytes = id
            .len()
            .checked_add(claim.len())
            .and_then(|n| n.checked_add(op.len()))
            .and_then(|n| n.checked_add(control_target.as_ref().map_or(0, String::len)))
            .and_then(|n| n.checked_add(fault.as_ref().map_or(0, String::len)))
            .ok_or_else(|| {
                registration_plan_error("registration metadata byte count overflow", span)
            })?;
        // Check row and metadata caps before interning any additional data for
        // this registration.
        let next_row_budget = self.budget.add_row(0, row_bytes, span)?;
        self.budget.charge_work(source_calls.len(), span)?;
        let call_set = self
            .source_pool
            .intern(source_calls, &mut self.budget, span)?;
        let telemetry_set = self
            .telemetry_pool
            .intern(telemetry_calls, &mut self.budget, span)?;
        self.budget.charge_work(1, span)?;
        self.budget.rows = next_row_budget.rows;
        self.budget.bytes = next_row_budget.bytes;
        self.seen_ids.try_reserve(1).map_err(|_| {
            registration_plan_error("unable to reserve registration identifier set", span)
        })?;
        self.plan.registrations.try_reserve(1).map_err(|_| {
            registration_plan_error("unable to reserve registration-plan row", span)
        })?;
        self.seen_ids.insert(id.clone());
        self.plan.registrations.push(PlannedRegistration {
            id,
            kind,
            claim,
            op,
            call_set,
            telemetry_set,
            credit,
            control_target,
            fault,
        });
        Ok(())
    }

    fn finish(mut self) -> EvidenceRegistrationPlan {
        self.plan.source_call_sets = self.source_pool.sets;
        self.plan.telemetry_call_sets = self.telemetry_pool.sets;
        self.plan.work_units = self.budget.work_units;
        self.plan
    }
}

/// Build the complete registration roster for an already checked document.
///
/// This planner does not read vector files or any other package path. Table
/// identities and call membership come from the checked Warrant declarations;
/// the normal generator separately verifies that the pinned TFV inputs exist.
/// The returned rows are ordered exactly as `build_suite` registers them.
fn build_evidence_registration_plan(
    file: &WarrantFile<'_>,
    checked: Option<&CheckedWarrantModule>,
    manifest: &BindingManifest,
    options: &EvidenceOptions,
    state_role_plan: Option<&crate::evidence::state_roles::CheckedStateRolePlan>,
    prerequisite_work: usize,
) -> Result<EvidenceRegistrationPlan, CodegenError> {
    let module = file.name;
    let v1 = file.version == Version::V1;
    let env = TyEnv::new(file);
    // Account for the bounded number of whole-declaration passes below before
    // any metadata tables are allocated. AST expression edges are charged as
    // they are indexed and expanded.
    let declaration_work = file
        .declarations
        .len()
        .checked_mul(8)
        .and_then(|units| units.checked_add(prerequisite_work))
        .filter(|units| *units <= MAX_EVIDENCE_REGISTRATION_WORK_UNITS)
        .ok_or_else(|| {
            registration_plan_error(
                "registration declarations exceed the deterministic work budget",
                file.span,
            )
        })?;
    let mut op_decls = Vec::new();
    let op_count = file
        .declarations
        .iter()
        .filter(|declaration| matches!(declaration, Declaration::Op(_)))
        .count();
    if op_count > MAX_EVIDENCE_REGISTRATION_ROWS || op_count > u32::MAX as usize {
        return Err(registration_plan_error(
            "operation table exceeds the planner index or row range",
            file.span,
        ));
    }
    op_decls.try_reserve(op_count).map_err(|_| {
        registration_plan_error("unable to reserve operation declaration table", file.span)
    })?;
    for declaration in &file.declarations {
        if let Declaration::Op(op) = declaration {
            op_decls.push(op);
        }
    }
    let mut operation_names = Vec::new();
    let mut op_index = HashMap::new();
    operation_names.try_reserve(op_decls.len()).map_err(|_| {
        registration_plan_error("unable to reserve operation-name table", file.span)
    })?;
    op_index
        .try_reserve(op_decls.len())
        .map_err(|_| registration_plan_error("unable to reserve operation index", file.span))?;
    let mut plan_bytes = 0usize;
    for (index, op) in op_decls.iter().enumerate() {
        plan_bytes = plan_bytes
            .checked_add(op.name.len())
            .filter(|n| *n <= MAX_EVIDENCE_REGISTRATION_PLAN_BYTES)
            .ok_or_else(|| {
                registration_plan_error(
                    "operation names exceed the registration-plan byte budget",
                    op.span,
                )
            })?;
        operation_names.push(op.name.to_string());
        op_index.insert(op.name, index as u32);
    }
    let mut op_names = HashSet::new();
    op_names.try_reserve(op_decls.len()).map_err(|_| {
        registration_plan_error("unable to reserve operation-name lookup", file.span)
    })?;
    op_names.extend(op_decls.iter().map(|op| op.name));

    let mut bound_ops = vec![false; op_decls.len()];
    let mut output_bound_by_op = vec![None; op_decls.len()];
    let mut ensure_ops = vec![false; op_decls.len()];
    let mut ensures_by_op = vec![None; op_decls.len()];
    let mut has_output_bound = false;
    if v1 {
        for declaration in &file.declarations {
            match declaration {
                Declaration::Bound(bound) => {
                    let Some(index) = op_index.get(bound.name).copied() else {
                        continue;
                    };
                    for row in &bound.rows {
                        if matches!(row.name, "heap" | "output") {
                            bound_ops[index as usize] = true;
                        }
                        if row.name == "output" {
                            output_bound_by_op[index as usize] = Some(&row.bound);
                            has_output_bound = true;
                        }
                    }
                }
                Declaration::Ensures(ensures) => {
                    let Some(index) = op_index.get(ensures.op).copied() else {
                        continue;
                    };
                    ensure_ops[index as usize] = true;
                    ensures_by_op[index as usize] = Some(ensures);
                }
                _ => {}
            }
        }
    }
    let roles = state_role_plan.map_or(&[][..], |plan| plan.roles.as_slice());
    let mut role_ops = vec![false; op_decls.len()];
    for role in roles {
        let Some(index) = op_index.get(role.op.as_str()).copied() else {
            return Err(unsupported(
                format!("role plan names unknown operation `{}`", role.op),
                file.span,
            ));
        };
        role_ops[index as usize] = true;
    }
    let b1_mixed =
        bound_ops.iter().any(|enabled| *enabled) && ensure_ops.iter().any(|enabled| *enabled);
    let mixed = b1_mixed || !roles.is_empty();
    let tracked_ops: Vec<bool> = (0..op_decls.len())
        .map(|index| mixed && (bound_ops[index] || ensure_ops[index] || role_ops[index]))
        .collect();

    let mut builder = EvidenceRegistrationPlanBuilder {
        plan: EvidenceRegistrationPlan {
            operation_names,
            source_call_sets: Vec::new(),
            telemetry_call_sets: Vec::new(),
            registrations: Vec::new(),
            state_role_plan: state_role_plan
                .filter(|role_plan| !role_plan.roles.is_empty())
                .cloned(),
            work_units: declaration_work,
        },
        source_pool: RegistrationCallSetPool::default(),
        telemetry_pool: RegistrationCallSetPool::default(),
        seen_ids: HashSet::new(),
        budget: RegistrationPlanBudget {
            rows: 0,
            call_edges: 0,
            bytes: plan_bytes,
            work_units: declaration_work,
        },
    };

    let row_id = |kind: &str, suffix: &str| format!("warrant/{module}/{kind}/{suffix}");

    let mut examples = Vec::new();
    let example_count = file
        .declarations
        .iter()
        .filter(|declaration| matches!(declaration, Declaration::Example(_)))
        .count();
    if example_count > MAX_EVIDENCE_REGISTRATION_ROWS {
        return Err(registration_plan_error(
            "example declarations exceed the registration row budget",
            file.span,
        ));
    }
    examples
        .try_reserve(example_count)
        .map_err(|_| registration_plan_error("unable to reserve example metadata", file.span))?;
    for declaration in &file.declarations {
        let Declaration::Example(example) = declaration else {
            continue;
        };
        let primary = find_operation_in_expr(&example.body, &op_names).ok_or_else(|| {
            unsupported(
                format!("example {} calls no operation", example.name),
                example.span,
            )
        })?;
        let calls = operation_call_indices(
            find_all_operations_in_expr(&example.body, &op_names),
            &op_index,
            &mut builder.budget,
            example.span,
        )?;
        examples.push(PlannedExample {
            name: example.name.to_string(),
            op: primary.to_string(),
            calls,
        });
    }
    for example in &examples {
        let telemetry = if mixed {
            telemetry_operation_indices(
                &example.calls,
                &tracked_ops,
                &mut builder.budget,
                file.span,
            )?
        } else {
            Vec::new()
        };
        builder.add(RegistrationPlanRow {
            id: row_id("example", &example.name),
            kind: "example",
            claim: String::new(),
            op: example.op.clone(),
            source_calls: &example.calls,
            telemetry_calls: &telemetry,
            credit: RegistrationCredit::Subject,
            control_target: None,
            fault: None,
            span: file.span,
        })?;
    }

    let classified = classify_claims(file)?;
    let mut claims = Vec::new();
    let claim_capacity = classified
        .len()
        .checked_add(op_decls.len().saturating_mul(2))
        .filter(|count| *count <= MAX_EVIDENCE_REGISTRATION_ROWS)
        .ok_or_else(|| {
            registration_plan_error(
                "claim declarations exceed the registration row budget",
                file.span,
            )
        })?;
    claims
        .try_reserve(claim_capacity)
        .map_err(|_| registration_plan_error("unable to reserve claim metadata", file.span))?;
    for claim in &classified {
        claims.push(PlannedClaim {
            name: claim.id.to_string(),
            op: claim.primary_op.clone().unwrap_or_default(),
            kind: claim.kind,
            calls: operation_call_indices(
                claim.operations.iter(),
                &op_index,
                &mut builder.budget,
                claim.span,
            )?,
            span: claim.span,
        });
    }
    let mut claim_names: HashSet<String> = HashSet::new();
    claim_names
        .try_reserve(claims.len())
        .map_err(|_| registration_plan_error("unable to reserve claim-name lookup", file.span))?;
    claim_names.extend(claims.iter().map(|claim| claim.name.clone()));
    for (op_index, op) in op_decls.iter().enumerate() {
        let output_claim_name = format!("{}/output-bound", op.name);
        if claim_names.contains(&output_claim_name) {
            continue;
        }
        if !has_output_bound || output_bound_by_op[op_index].is_none() {
            continue;
        }
        if !op.static_params.is_empty() {
            return Err(unsupported(
                format!("operation `{}`: an `output` bound on an operation with static widths is not supported", op.name),
                op.span,
            ));
        }
        claims.push(PlannedClaim {
            name: output_claim_name,
            op: op.name.to_string(),
            kind: ClaimKind::Subject,
            calls: vec![op_index as u32],
            span: op.span,
        });
    }
    for (op_index, op) in op_decls.iter().enumerate() {
        let Some(ensures) = ensures_by_op[op_index] else {
            continue;
        };
        claims.push(PlannedClaim {
            name: format!("{}/post", op.name),
            op: op.name.to_string(),
            kind: ClaimKind::Subject,
            calls: vec![op_index as u32],
            span: ensures.span,
        });
    }
    for claim in &claims {
        if claim.kind == ClaimKind::Lemma {
            builder.add(RegistrationPlanRow {
                id: row_id("lemma", &claim.name),
                kind: "lemma",
                claim: claim.name.clone(),
                op: String::new(),
                source_calls: &claim.calls,
                telemetry_calls: &[],
                credit: RegistrationCredit::ModelLemma,
                control_target: None,
                fault: None,
                span: claim.span,
            })?;
            continue;
        }
        let telemetry = if mixed {
            telemetry_operation_indices(
                &claim.calls,
                &tracked_ops,
                &mut builder.budget,
                claim.span,
            )?
        } else {
            Vec::new()
        };
        for kind in ["exhaustive", "property", "fuzz"] {
            builder.add(RegistrationPlanRow {
                id: row_id(kind, &claim.name),
                kind,
                claim: claim.name.clone(),
                op: claim.op.clone(),
                source_calls: &claim.calls,
                telemetry_calls: &telemetry,
                credit: RegistrationCredit::Subject,
                control_target: None,
                fault: None,
                span: claim.span,
            })?;
        }
    }

    let mut planned_tables = Vec::new();
    let table_count = file
        .declarations
        .iter()
        .filter(|declaration| matches!(declaration, Declaration::Vectors(_)))
        .count();
    if table_count > MAX_EVIDENCE_REGISTRATION_ROWS {
        return Err(registration_plan_error(
            "table declarations exceed the registration row budget",
            file.span,
        ));
    }
    planned_tables
        .try_reserve(table_count)
        .map_err(|_| registration_plan_error("unable to reserve table metadata", file.span))?;
    for declaration in &file.declarations {
        let Declaration::Vectors(table) = declaration else {
            continue;
        };
        let op = find_operation_in_expr(&table.holds, &op_names).ok_or_else(|| {
            unsupported(
                format!("table {} calls no operation", table.name),
                table.span,
            )
        })?;
        let calls = operation_call_indices(
            find_all_operations_in_expr(&table.holds, &op_names),
            &op_index,
            &mut builder.budget,
            table.span,
        )?;
        planned_tables.push(PlannedTable {
            name: table.name.to_string(),
            op: op.to_string(),
            calls,
            span: table.span,
        });
    }
    for table in &planned_tables {
        let telemetry = if mixed {
            telemetry_operation_indices(
                &table.calls,
                &tracked_ops,
                &mut builder.budget,
                table.span,
            )?
        } else {
            Vec::new()
        };
        builder.add(RegistrationPlanRow {
            id: row_id("table", &table.name),
            kind: "table",
            claim: table.name.clone(),
            op: table.op.clone(),
            source_calls: &table.calls,
            telemetry_calls: &telemetry,
            credit: RegistrationCredit::Subject,
            control_target: None,
            fault: None,
            span: table.span,
        })?;
    }

    if claims.is_empty() {
        return Err(unsupported(
            "document has no claims to generate evidence for",
            file.span,
        ));
    }
    // WX-F driver rows are diagnostics and therefore never receive subject
    // credit. Their identities come from the checked operation and driver
    // declarations, not from any inferred source call.
    for op in &op_decls {
        let Some(driver) = manifest
            .bindings
            .get(op.name)
            .and_then(|binding| binding.driver.as_ref())
        else {
            continue;
        };
        let controls = &manifest.bindings[op.name].negative_controls;
        let obligations = driver_gen::obligation_names(op, &env, driver, controls, options)?;
        for obligation in obligations {
            builder.add(RegistrationPlanRow {
                id: row_id("driver", &format!("{}/{obligation}", op.name)),
                kind: "driver",
                claim: String::new(),
                op: op.name.to_string(),
                source_calls: &[],
                telemetry_calls: &[],
                credit: RegistrationCredit::DriverDiagnostic,
                control_target: None,
                fault: Some(obligation.to_string()),
                span: op.span,
            })?;
        }
    }

    let mut shape_by_op = BTreeMap::new();
    let mut faults_by_op: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (op_number, op) in op_decls.iter().enumerate() {
        let binding = &manifest.bindings[op.name];
        let shape = if binding.driver.is_some() {
            Shape::Driver
        } else {
            shape_of(op, v1, &env)?
        };
        validate_fault_shape_eligibility(op, shape, binding)?;
        match shape {
            Shape::Composite => {
                let limit = output_bound_by_op[op_number]
                    .map(|expr| limit_param(op, expr, v1, &env))
                    .transpose()?
                    .flatten();
                composite_metadata(
                    op,
                    CompositeTypeContext {
                        env: &env,
                        checked_op: checked.and_then(|m| m.operations.get(op.name)),
                    },
                    &binding.negative_controls,
                    options,
                    limit,
                )?;
            }
            Shape::Inout => {
                inout::inout_metadata(op, &env, &binding.negative_controls, options)?;
            }
            Shape::ScalarV1(_) => {
                scalar_v1_argument_types(op, options, &binding.negative_controls)?;
            }
            _ => {}
        }
        shape_by_op.insert(op.name.to_string(), shape);
        let faults = if shape.faults().is_empty() {
            binding.negative_controls.clone()
        } else {
            shape
                .faults()
                .iter()
                .map(|(name, _)| name.to_string())
                .collect()
        };
        faults_by_op.insert(op.name.to_string(), faults);
    }

    let target_names = ["example", "exhaustive", "property", "fuzz", "table"];
    let mut control_groups: HashMap<(u8, u32), Vec<PlannedMemberRef>> = HashMap::new();
    for (index, example) in examples.iter().enumerate() {
        index_control_membership(
            &mut control_groups,
            &mut builder,
            0,
            PlannedMemberRef::Example(index),
            &example.calls,
            file.span,
        )?;
    }
    for (index, claim) in claims.iter().enumerate() {
        if claim.kind != ClaimKind::Subject {
            continue;
        }
        for target in 1..=3 {
            index_control_membership(
                &mut control_groups,
                &mut builder,
                target,
                PlannedMemberRef::Claim(index),
                &claim.calls,
                claim.span,
            )?;
        }
    }
    for (index, table) in planned_tables.iter().enumerate() {
        index_control_membership(
            &mut control_groups,
            &mut builder,
            4,
            PlannedMemberRef::Table(index),
            &table.calls,
            table.span,
        )?;
    }

    // BTreeMap iteration preserves the producer's lexical operation ordering;
    // the inverted membership index avoids rescanning every example/claim/table
    // for every operation.
    for op in shape_by_op.keys() {
        let Some(operation) = op_index.get(op.as_str()).copied() else {
            return Err(unsupported(
                format!("planned control operation `{op}` is unknown"),
                file.span,
            ));
        };
        let faults = &faults_by_op[op];
        for (target_index, target) in target_names.iter().enumerate() {
            builder.budget.charge_work(1, file.span)?;
            let Some(members) = control_groups.get(&(target_index as u8, operation)) else {
                continue;
            };
            let mut union_work = 0usize;
            for member in members {
                union_work = union_work
                    .checked_add(
                        planned_member_calls(*member, &examples, &claims, &planned_tables).len(),
                    )
                    .ok_or_else(|| {
                        registration_plan_error("control union work overflow", file.span)
                    })?;
            }
            // Bound the complete candidate expansion before allocating it.
            let expansion_work = union_work
                .checked_mul(2)
                .ok_or_else(|| registration_plan_error("control union work overflow", file.span))?;
            builder.budget.charge_work(expansion_work, file.span)?;
            builder.budget.check_edges_add(union_work, file.span)?;
            let mut seen_calls = HashSet::<u32>::new();
            seen_calls
                .try_reserve(union_work.min(op_decls.len()))
                .map_err(|_| {
                    registration_plan_error("unable to reserve control call set", file.span)
                })?;
            let mut calls = Vec::new();
            calls
                .try_reserve(union_work.min(op_decls.len()))
                .map_err(|_| {
                    registration_plan_error("unable to reserve control call union", file.span)
                })?;
            for member in members {
                for call in planned_member_calls(*member, &examples, &claims, &planned_tables) {
                    if seen_calls.insert(*call) {
                        calls.push(*call);
                    }
                }
            }
            for fault in faults {
                builder.add(RegistrationPlanRow {
                    id: row_id("negctl", &format!("{target}/{op}/{fault}")),
                    kind: "negctl",
                    claim: String::new(),
                    op: op.clone(),
                    source_calls: &calls,
                    telemetry_calls: &[],
                    credit: RegistrationCredit::NegativeControl,
                    control_target: Some((*target).to_string()),
                    fault: Some(fault.clone()),
                    span: file.span,
                })?;
            }
        }
    }

    Ok(builder.finish())
}

// The source has already passed the parser's node, size and depth caps. Charge
// one source traversal for authentication/role indexing and an upper bound
// of two document traversals (labels/bounds, then exercise) per driver.
fn prerequisite_scan_work(
    bytes: usize,
    drivers: usize,
    span: (usize, usize),
) -> Result<usize, CodegenError> {
    drivers
        .checked_mul(2)
        .and_then(|n| n.checked_add(1))
        .and_then(|passes| passes.checked_mul(bytes))
        .filter(|units| *units <= MAX_EVIDENCE_REGISTRATION_WORK_UNITS)
        .ok_or_else(|| {
            registration_plan_error(
                "driver prerequisites exceed the deterministic work budget",
                span,
            )
        })
}

/// Derive the complete static registration roster for a checked Warrant and
/// its parsed evidence-binding snapshot.
///
/// The planner derives table identity and operation membership from the
/// Warrant AST, so callers do not need to read pinned table files. It returns
/// every positive, synthetic, diagnostic, and negative-control registration in
/// the exact order used by the generated suite.
pub fn plan_evidence_registrations(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    bindings: &EvidenceBindingFile,
    options: &EvidenceOptions,
    context: crate::evidence::state_roles::EvidenceSourceContext<'_, '_, '_>,
) -> Result<EvidenceRegistrationPlan, CodegenError> {
    refuse_in_lane(file, Lane::RustEvidence)?;
    // Driver exercise checks can visit every expression once per driven operation.
    // The raw source size bounds the number of tokens/nodes visited in each scan.
    // Charge those scans before performing the first one, including on error paths.
    let driver_count = bindings
        .manifest
        .bindings
        .values()
        .filter(|b| b.driver.is_some())
        .count();
    let prerequisite_work =
        prerequisite_scan_work(context.warrant.original().len(), driver_count, file.span)?;
    if options.package_crate != bindings.manifest.package
        || options.spec_path != bindings.spec
        || options.seed != bindings.seed
        || options.property_cases != bindings.property_cases
        || options.fuzz_iterations != bindings.fuzz_iterations
        || options.negctl_fuzz_iterations != bindings.negctl_fuzz_iterations
        || options.exhaustive_budget != bindings.exhaustive_budget
        || options.arg_types != bindings.arg_types
        || options.hosts != bindings.hosts
    {
        return Err(unsupported(
            "registration-plan options do not match the parsed binding snapshot",
            file.span,
        ));
    }
    let role_plan = crate::evidence::state_roles::derive_checked_state_roles(
        file,
        checked,
        bindings,
        context,
        &options.spec_sha256,
    )?;
    validate_bindings(checked, &bindings.manifest).map_err(|e| CodegenError {
        code: DiagnosticCode::W0704,
        kind: CodegenErrorKind::MissingBinding(format!("{:?}", e.kind)),
        span: e.span,
    })?;
    let evaluator_work = crate::driver::validate_driver_consistency_bounded(
        file,
        bindings,
        MAX_EVIDENCE_REGISTRATION_WORK_UNITS - prerequisite_work,
    )
    .map_err(|e| {
        if e.code == CheckerCode::W0602 {
            return registration_plan_error(
                "driver evaluations exceed the registration work budget",
                e.span,
            );
        }
        let detail = format!("{:?}", e.kind);
        let (code, kind) = match e.code {
            CheckerCode::W0711 => (
                DiagnosticCode::W0711,
                CodegenErrorKind::DriverInconsistency(detail),
            ),
            CheckerCode::W0502 => (
                DiagnosticCode::W0502,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            CheckerCode::W0701 => (
                DiagnosticCode::W0701,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            CheckerCode::W0601 => (
                DiagnosticCode::W0601,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            _ => (
                DiagnosticCode::W0704,
                CodegenErrorKind::DriverInconsistency(detail),
            ),
        };
        CodegenError {
            code,
            kind,
            span: e.span,
        }
    })?;
    build_evidence_registration_plan(
        file,
        Some(checked),
        &bindings.manifest,
        options,
        Some(&role_plan),
        prerequisite_work + evaluator_work,
    )
}

/// The shape of values a column of generator type `t` carries in a TFV row.
fn shape_of_ty(t: &Ty) -> ColShape {
    match t {
        Ty::Bool => ColShape::Bool,
        Ty::U8 => ColShape::fixed(FixedTy::U8),
        Ty::U64 => ColShape::fixed(FixedTy::U64),
        Ty::Nat | Ty::NatCount => ColShape::nat(),
        Ty::Fx(f) | Ty::FxEdge(f) => ColShape::fixed(*f),
        Ty::Bytes => ColShape::Bytes,
        Ty::BytesHinted(_) => ColShape::Bytes,
        Ty::BytesN(n) => ColShape::BytesN(*n),
        Ty::Tuple(cs) => ColShape::Tuple(cs.iter().map(shape_of_ty).collect()),
        Ty::Data { name, ctors, .. } => {
            // A record has one constructor (named like the type) and is its
            // field list; a variant has at least two.
            if ctors.len() == 1 && ctors[0].0 == *name {
                ColShape::Tuple(ctors[0].1.iter().map(shape_of_ty).collect())
            } else {
                ColShape::Variant(
                    ctors
                        .iter()
                        .map(|(c, fs)| (c.clone(), fs.iter().map(shape_of_ty).collect()))
                        .collect(),
                )
            }
        }
        Ty::Opt(t) => ColShape::Opt(Box::new(shape_of_ty(t))),
        Ty::List(t) => ColShape::List(Box::new(shape_of_ty(t))),
        Ty::ListDriven => ColShape::List(Box::new(shape_of_ty(&Ty::Bytes))),
        Ty::Res(t, cases, _) => ColShape::Result(Box::new(shape_of_ty(t)), cases.clone()),
    }
}

/// The generator types of a table's columns, in declaration order.
fn column_tys<'a>(
    v: &crate::parser::VectorsDecl<'a>,
    env: &TyEnv<'a>,
) -> Result<Vec<Ty>, CodegenError> {
    v.columns
        .iter()
        .map(|c| ty_of_type(&c.ty, env, true, c.span, 0))
        .collect()
}

/// Load and verify every `vectors` table of a v1 document from the fixtures
/// root `root` (see [`crate::vectors`] for the order of the checks): the pin is
/// compared before the file is parsed, sizes and row counts are capped, symlinks
/// are refused, and every row is decoded against its column types.  Nothing is
/// fetched from anywhere else.
pub fn load_document_tables(
    file: &WarrantFile<'_>,
    root: &Path,
) -> Result<Vec<LoadedTable>, CodegenError> {
    refuse_in_lane(file, Lane::RustEvidence)?;
    let env = TyEnv::new(file);
    let mut out: Vec<LoadedTable> = Vec::new();
    let table_count = file
        .declarations
        .iter()
        .filter(|d| matches!(d, Declaration::Vectors(_)))
        .count();
    if table_count > vectors::MAX_DOCUMENT_TABLES {
        return Err(CodegenError {
            code: DiagnosticCode::W0602,
            kind: CodegenErrorKind::UnsupportedTarget(format!(
                "{table_count} tables exceed the cap of {} per document",
                vectors::MAX_DOCUMENT_TABLES
            )),
            span: file.span,
        });
    }
    let mut held_bytes: u64 = 0;
    // The row budget of the whole document is checked before any file is
    // touched: refusing 250,001 declared rows must not first read 100,000-row
    // files.  (Saturating, so a hostile `rows` cannot wrap the sum.)
    let mut total: u64 = 0;
    for d in &file.declarations {
        let Declaration::Vectors(v) = d else { continue };
        total = total.saturating_add(v.rows);
        if v.rows > crate::checker::MAX_TABLE_ROWS || total > crate::checker::MAX_DOCUMENT_ROWS {
            return Err(CodegenError {
                code: DiagnosticCode::W0602,
                kind: CodegenErrorKind::UnsupportedTarget(format!(
                    "table {} exceeds the row budget ({} per table, {} per document)",
                    v.name,
                    crate::checker::MAX_TABLE_ROWS,
                    crate::checker::MAX_DOCUMENT_ROWS
                )),
                span: v.span,
            });
        }
    }
    for d in &file.declarations {
        let Declaration::Vectors(v) = d else { continue };
        let shapes: Vec<(String, ColShape)> = column_tys(v, &env)?
            .iter()
            .zip(&v.columns)
            .map(|(t, c)| (c.name.to_string(), shape_of_ty(t)))
            .collect();
        let table = vectors::load_table(v, &shapes, root)?;
        held_bytes = held_bytes.saturating_add(table.bytes.len() as u64);
        if held_bytes > vectors::MAX_DOCUMENT_BYTES {
            return Err(CodegenError {
                code: DiagnosticCode::W0602,
                kind: CodegenErrorKind::UnsupportedTarget(format!(
                    "the tables of this document hold more than {} bytes together",
                    vectors::MAX_DOCUMENT_BYTES
                )),
                span: v.span,
            });
        }
        out.push(table);
    }
    Ok(out)
}

/// Compile `file` into the evidence harness source (see module docs).
pub fn compile_rust_evidence_harness(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    bindings: &EvidenceBindingFile,
    options: &EvidenceOptions,
) -> Result<String, CodegenError> {
    compile_rust_evidence_harness_with_tables(file, checked, bindings, options, &TableSet::NONE)
}

/// [`compile_rust_evidence_harness`] for a document with `vectors` tables.
pub fn compile_rust_evidence_harness_with_tables(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    bindings: &EvidenceBindingFile,
    options: &EvidenceOptions,
    tables: &TableSet<'_>,
) -> Result<String, CodegenError> {
    refuse_in_lane(file, Lane::RustEvidence)?;
    if !bindings.state_roles.is_empty() {
        return Err(unsupported(
            "D005b2 role bindings require the source-pinned generation entry point",
            file.span,
        ));
    }
    validate_bindings(checked, &bindings.manifest).map_err(|e| CodegenError {
        code: DiagnosticCode::W0704,
        kind: CodegenErrorKind::MissingBinding(format!("{:?}", e.kind)),
        span: e.span,
    })?;
    // WX-F slices 2-3: driver records are typed and fault-checked against
    // the document before generation (which still refuses every driver op,
    // W0704, until the evaluation slice). The code survives the boundary:
    // flattening to W0704 would hide which rule failed from `--check`
    // output. The wildcard is unreachable (the driver check emits only the
    // four codes below) but stays fail-closed rather than panicking.
    validate_driver_consistency(file, bindings).map_err(|e| {
        let detail = format!("{:?}", e.kind);
        let (code, kind) = match e.code {
            CheckerCode::W0711 => (
                DiagnosticCode::W0711,
                CodegenErrorKind::DriverInconsistency(detail),
            ),
            CheckerCode::W0502 => (
                DiagnosticCode::W0502,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            CheckerCode::W0701 => (
                DiagnosticCode::W0701,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            CheckerCode::W0601 => (
                DiagnosticCode::W0601,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            unexpected => {
                debug_assert!(
                    false,
                    "driver check emitted unexpected code {unexpected:?}; update this mapping"
                );
                (
                    DiagnosticCode::W0704,
                    CodegenErrorKind::MissingBinding(detail),
                )
            }
        };
        CodegenError {
            code,
            kind,
            span: e.span,
        }
    })?;
    generate_evidence_harness_with_tables_checked(
        file,
        &bindings.manifest,
        options,
        tables,
        Some(checked),
        None,
        false,
    )
}

/// Compile a role-enabled harness from the exact immutable source buffers used
/// by the caller's parser and binding loader. All adapter and generation
/// options must agree with the parsed binding snapshot.
pub fn compile_rust_evidence_harness_with_source_context(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    bindings: &EvidenceBindingFile,
    options: &EvidenceOptions,
    tables: &TableSet<'_>,
    context: crate::evidence::state_roles::EvidenceSourceContext<'_, '_, '_>,
) -> Result<String, CodegenError> {
    refuse_in_lane(file, Lane::RustEvidence)?;
    let matches_bindings = options.package_crate == bindings.manifest.package
        && options.spec_path == bindings.spec
        && options.seed == bindings.seed
        && options.property_cases == bindings.property_cases
        && options.fuzz_iterations == bindings.fuzz_iterations
        && options.negctl_fuzz_iterations == bindings.negctl_fuzz_iterations
        && options.exhaustive_budget == bindings.exhaustive_budget
        && options.arg_types == bindings.arg_types
        && options.hosts == bindings.hosts;
    if !matches_bindings {
        return Err(unsupported(
            "D005b2 generation options do not match the parsed evidence binding snapshot",
            file.span,
        ));
    }
    let plan = crate::evidence::state_roles::derive_checked_state_roles(
        file,
        checked,
        bindings,
        context,
        &options.spec_sha256,
    )?;
    if plan.roles.is_empty() {
        return compile_rust_evidence_harness_with_tables(file, checked, bindings, options, tables);
    }
    validate_bindings(checked, &bindings.manifest).map_err(|e| CodegenError {
        code: DiagnosticCode::W0704,
        kind: CodegenErrorKind::MissingBinding(format!("{:?}", e.kind)),
        span: e.span,
    })?;
    validate_driver_consistency(file, bindings).map_err(|e| {
        let detail = format!("{:?}", e.kind);
        let (code, kind) = match e.code {
            CheckerCode::W0711 => (
                DiagnosticCode::W0711,
                CodegenErrorKind::DriverInconsistency(detail),
            ),
            CheckerCode::W0502 => (
                DiagnosticCode::W0502,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            CheckerCode::W0701 => (
                DiagnosticCode::W0701,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            CheckerCode::W0601 => (
                DiagnosticCode::W0601,
                CodegenErrorKind::DriverFaultSet(detail),
            ),
            _ => (
                DiagnosticCode::W0704,
                CodegenErrorKind::MissingBinding(detail),
            ),
        };
        CodegenError {
            code,
            kind,
            span: e.span,
        }
    })?;
    generate_evidence_harness_with_tables_checked(
        file,
        &bindings.manifest,
        options,
        tables,
        Some(checked),
        Some(&plan),
        false,
    )
}

/// [`compile_rust_evidence_harness`] without the binding/contract validation
/// step: translation only.  Exposed so the translator's refusals can be tested
/// on documents that the type checker would reject earlier.
pub fn generate_evidence_harness(
    file: &WarrantFile<'_>,
    manifest: &BindingManifest,
    options: &EvidenceOptions,
) -> Result<String, CodegenError> {
    generate_evidence_harness_with_tables(file, manifest, options, &TableSet::NONE)
}

/// [`generate_evidence_harness`] for a document with `vectors` tables.
pub fn generate_evidence_harness_with_tables(
    file: &WarrantFile<'_>,
    manifest: &BindingManifest,
    options: &EvidenceOptions,
    table_set: &TableSet<'_>,
) -> Result<String, CodegenError> {
    generate_evidence_harness_with_tables_checked(
        file, manifest, options, table_set, None, None, false,
    )
}

fn generate_evidence_harness_with_tables_checked(
    file: &WarrantFile<'_>,
    manifest: &BindingManifest,
    options: &EvidenceOptions,
    table_set: &TableSet<'_>,
    checked: Option<&CheckedWarrantModule>,
    state_role_plan: Option<&crate::evidence::state_roles::CheckedStateRolePlan>,
    // Set only by this function's own second pass (see `seqbuild` below): the
    // document builds sequences, so it is composite and metered.
    builds_sequences: bool,
) -> Result<String, CodegenError> {
    refuse_in_lane(file, Lane::RustEvidence)?;
    let _ = state_role_plan;
    // Everything spliced into generated Rust source as code must be an
    // identifier; the spec path lands inside a string literal and must not be
    // able to close it.  The bindings parser checks the same things, but a
    // caller may build a manifest by hand, so the generator checks again.
    if !is_rust_identifier(&options.package_crate) {
        return Err(unsupported(
            format!(
                "package `{}` is not a Rust identifier",
                options.package_crate
            ),
            (0, 0),
        ));
    }
    validate_host_spec(&options.hosts)
        .map_err(|e| unsupported(format!("host spec: {e}"), (0, 0)))?;
    if options.spec_path.contains(['"', '\\', '\n', '\r']) {
        return Err(unsupported(
            format!("spec path {:?} cannot be embedded", options.spec_path),
            (0, 0),
        ));
    }
    for (op, b) in &manifest.bindings {
        // WX-F slice 4: driven operations generate a driver adapter. A
        // hand-built record bypasses the line parser, so every string it
        // splices into generated source is re-validated here.
        match (&b.export, &b.driver) {
            (Some(_), Some(_)) => {
                return Err(CodegenError {
                    code: DiagnosticCode::W0704,
                    kind: CodegenErrorKind::MissingBinding(format!(
                        "operation `{op}` has both export= and driver"
                    )),
                    span: (0, 0),
                });
            }
            (None, None) => {
                return Err(unsupported(
                    format!("operation `{op}` has neither export= nor driver"),
                    (0, 0),
                ));
            }
            (None, Some(d)) => {
                validate_driver_record_strings(d)
                    .map_err(|e| unsupported(format!("operation `{op}`: {e}"), (0, 0)))?;
            }
            (Some(_), None) => {}
        }
        if let Some(export) = b.export.as_deref() {
            // VER04k section 4.6: an operation with `inout=` may name a method or a
            // function by a Rust path (at most 8 segments); every other export is an
            // identifier, as it always was.
            let has_inout = options
                .hosts
                .ops
                .get(op)
                .is_some_and(|h| !h.inout.is_empty());
            let export_ok = if has_inout {
                is_rust_path(export) && export.split("::").count() <= MAX_EXPORT_SEGMENTS
            } else {
                is_rust_identifier(export)
            };
            if !export_ok {
                return Err(unsupported(
                    format!("export `{export}` of operation `{op}` is not a Rust identifier"),
                    (0, 0),
                ));
            }
        }
        if let Some(n) = &b.error_normalization {
            if !is_rust_identifier(&n.error_case) {
                return Err(unsupported(
                    format!(
                        "error case `{}` of operation `{op}` is not an identifier",
                        n.error_case
                    ),
                    (0, 0),
                ));
            }
        }
    }
    for d in &file.declarations {
        if let Declaration::Op(o) = d {
            if !manifest.bindings.contains_key(o.name) {
                return Err(CodegenError {
                    code: DiagnosticCode::W0704,
                    kind: CodegenErrorKind::MissingBinding(format!(
                        "operation {} has no binding",
                        o.name
                    )),
                    span: o.span,
                });
            }
        }
    }
    let module = file.name;
    let v1 = file.version == Version::V1;
    let env = TyEnv::new(file);
    // D202b's first profile deliberately excludes any package with a WX-F
    // driver binding: its current driven-work counter spans several members.
    let has_driver_binding = manifest
        .bindings
        .values()
        .any(|binding| binding.driver.is_some());

    // WX-E: every declared table must have been loaded (and verified) by the
    // caller; the copies' directory is embedded in a string literal, so it must
    // obey the path rules.
    let mut table_decls: Vec<(&crate::parser::VectorsDecl<'_>, &LoadedTable, Vec<Ty>)> = Vec::new();
    for d in &file.declarations {
        let Declaration::Vectors(v) = d else { continue };
        if !v1 {
            return Err(unsupported("a `vectors` table in a v0 document", v.span));
        }
        let Some(t) = table_set.tables.iter().find(|t| t.name == v.name) else {
            return Err(CodegenError {
                code: DiagnosticCode::W0708,
                kind: CodegenErrorKind::UnsupportedTarget(format!(
                    "table {} was not loaded: use load_document_tables and the *_with_tables entry points",
                    v.name
                )),
                span: v.span,
            });
        };
        if t.sha256 != v.sha256 || t.source != v.source || t.rows.len() as u64 != v.rows {
            return Err(CodegenError {
                code: DiagnosticCode::W0708,
                kind: CodegenErrorKind::UnsupportedTarget(format!(
                    "table {}: the loaded file is not the one the document pins",
                    v.name
                )),
                span: v.span,
            });
        }
        // A table no constant function fails can never be failed by a fault of
        // VER04h section 6 either (VER04j section 5.3 item 4).
        if vectors::is_constant_output(t, &v.holds) {
            return Err(CodegenError {
                code: DiagnosticCode::W0601,
                kind: CodegenErrorKind::UnsupportedTarget(format!(
                    "table {} is not discriminating: its expected column is the same in every row",
                    v.name
                )),
                span: v.span,
            });
        }
        table_decls.push((v, t, column_tys(v, &env)?));
    }
    if !table_decls.is_empty() && !valid_table_path(table_set.dir) {
        return Err(unsupported(
            format!("table directory {:?} breaks the path rules", table_set.dir),
            file.span,
        ));
    }
    {
        let mut upper = BTreeSet::new();
        for (v, _, _) in &table_decls {
            if !upper.insert(v.name.to_uppercase()) {
                return Err(unsupported(
                    format!(
                        "table name `{}` collides with another table when upper-cased",
                        v.name
                    ),
                    v.span,
                ));
            }
        }
    }
    let plain_column = |t: &Ty| {
        matches!(
            t,
            Ty::Bool
                | Ty::Fx(_)
                | Ty::FxEdge(_)
                | Ty::Nat
                | Ty::NatCount
                | Ty::Bytes
                | Ty::BytesN(_)
        )
    };
    let tables_need_comp = table_decls
        .iter()
        .any(|(_, _, tys)| tys.iter().any(|t| !plain_column(t)));
    // WX-G: a document with an `ensures` block monitors its calls, and the panic
    // containment that reports a violation is the composite machinery's.
    let has_post = v1
        && file
            .declarations
            .iter()
            .any(|d| matches!(d, Declaration::Ensures(_)));
    let comp = v1
        && (tables_need_comp
            || has_post
            || builds_sequences
            || uses_composites(file, &env)
            || file.declarations.iter().any(|d| {
                matches!(d, Declaration::Op(o) if matches!(shape_of(o, v1, &env), Ok(Shape::Composite | Shape::Inout)))
            }));

    // WX-H: the `heap` and `output` rows of each operation's `bound` (v1 only).
    // A document with at least one of them gets the allocation observer.
    #[derive(Default)]
    struct ObsOp<'f, 'a> {
        heap: Option<&'f Expression<'a>>,
        output: Option<&'f Expression<'a>>,
    }
    let mut obs_ops: BTreeMap<&str, ObsOp<'_, '_>> = BTreeMap::new();
    if v1 {
        for d in &file.declarations {
            if let Declaration::Bound(b) = d {
                for r in &b.rows {
                    match r.name {
                        "heap" => obs_ops.entry(b.name).or_default().heap = Some(&r.bound),
                        "output" => obs_ops.entry(b.name).or_default().output = Some(&r.bound),
                        _ => {}
                    }
                }
            }
        }
    }
    let obs = !obs_ops.is_empty();
    let b1_mixed_monitors = has_post && obs;
    let state_roles = state_role_plan.map_or(&[][..], |plan| plan.roles.as_slice());
    let role_enabled = !state_roles.is_empty();
    let mixed_monitors = b1_mixed_monitors || role_enabled;
    let role_by_op: BTreeMap<&str, &crate::evidence::state_roles::CheckedStateRole> = state_roles
        .iter()
        .map(|role| (role.op.as_str(), role))
        .collect();

    let mut models = HashSet::new();
    let mut errors = HashSet::new();
    let mut ops: HashMap<String, usize> = HashMap::new();
    let mut op_decls: Vec<&OpDecl<'_>> = Vec::new();
    for d in &file.declarations {
        match d {
            Declaration::Model(m) if m.body.is_some() => {
                models.insert(m.name.to_string());
            }
            Declaration::Error(e) => {
                errors.insert(e.name.to_string());
            }
            Declaration::Op(o) => {
                ops.insert(o.name.to_string(), o.static_params.len());
                op_decls.push(o);
            }
            _ => {}
        }
    }
    let op_names: HashSet<&str> = op_decls.iter().map(|o| o.name).collect();
    for name in obs_ops.keys() {
        if !op_names.contains(name) {
            return Err(unsupported(
                format!("bound of unknown operation `{name}`"),
                file.span,
            ));
        }
    }

    let mut widths: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    let mut body = String::new();
    let mut features: BTreeSet<&str> = BTreeSet::new();
    features.insert(if v1 { "v1" } else { "v0" });
    features.insert(if comp { "comp" } else { "plain" });
    // The shared mixed publication runtime lives beside the observer support
    // types. B2-only uses the ticket/telemetry half without adding B1
    // observation rows, so include those support types for every mixed doc.
    if obs || mixed_monitors {
        features.insert("obs");
    } else {
        features.insert("noobs");
    }
    if has_post {
        features.insert("post");
    }
    if mixed_monitors {
        features.insert("mixed");
    } else {
        features.insert("obs_legacy");
    }
    if role_enabled {
        features.insert("state_roles");
    }
    if b1_mixed_monitors {
        features.insert("b1mixed");
    }
    if !table_decls.is_empty() {
        features.insert("vec");
    }

    // Model functions.
    for d in &file.declarations {
        if let Declaration::Model(m) = d {
            if let Some(b) = &m.body {
                let mut cx = Cx {
                    binders: m.params.iter().map(|p| p.name.to_string()).collect(),
                    models: &models,
                    ops: &ops,
                    errors: &errors,
                    allow_ops: false,
                    widths: &mut widths,
                    v1,
                    ctors: &env.ctors,
                    example_call_tracking: None,
                    claim_call_tracking: None,
                    metered: builds_sequences,
                };
                let mut params: Vec<String> = m
                    .params
                    .iter()
                    .map(|p| format!("b_{}: V", p.name))
                    .collect();
                // A model runs under its caller's meter.
                if builds_sequences {
                    params.insert(0, "mt: &Meter".to_string());
                }
                let attr = if comp {
                    "#[allow(unused_variables, unused_mut)]\n"
                } else {
                    ""
                };
                let _ = write!(
                    body,
                    "{attr}fn model_{}({}) -> V {{\n    {}\n}}\n\n",
                    m.name,
                    params.join(", "),
                    emit_node(b, &mut cx)?
                );
            }
        }
    }

    // WX-G: one monitor per `ensures` block (VER04k section 4.7).
    let mut ensures_of: BTreeMap<&str, &EnsuresDecl<'_>> = BTreeMap::new();
    for d in &file.declarations {
        if let Declaration::Ensures(e) = d {
            let Some(o) = op_decls.iter().find(|o| o.name == e.op) else {
                return Err(unsupported(
                    format!("ensures of unknown operation `{}`", e.op),
                    e.span,
                ));
            };
            if obs_ops.contains_key(e.op) && !b1_mixed_monitors {
                return Err(unsupported(
                    format!(
                        "operation `{}` has both an `ensures` block and an observed `bound`",
                        e.op
                    ),
                    o.span,
                ));
            }
            let generated_post = if b1_mixed_monitors || role_by_op.contains_key(e.op) {
                inout::post_monitor_mixed(
                    o,
                    e,
                    &models,
                    &ops,
                    &errors,
                    &env.ctors,
                    &mut widths,
                    role_by_op
                        .get(e.op)
                        .filter(|role| role.role == crate::binding::StateRole::Step)
                        .and_then(|role| role.closure.as_ref())
                        .and_then(|row| usize::try_from(row.row).ok()),
                    role_by_op.get(e.op).is_some_and(|role| {
                        role.role == crate::binding::StateRole::Init && role.init_example.is_some()
                    }),
                    builds_sequences,
                )?
            } else {
                inout::post_monitor(
                    o,
                    e,
                    &models,
                    &ops,
                    &errors,
                    &env.ctors,
                    &mut widths,
                    builds_sequences,
                )?
            };
            body.push_str(&generated_post);
            ensures_of.insert(e.op, e);
        }
    }
    // W0601: an example may not contradict the postcondition of its operation.
    inout::check_examples_against_ensures(file, &ensures_of)?;
    let mut post_rows: Vec<(String, usize)> = ensures_of
        .iter()
        .map(|(op, e)| (op.to_string(), e.rows.len()))
        .collect();
    post_rows.sort();

    // Examples.
    struct Ex {
        name: String,
        op: String,
        /// D202b's current example slice covers only unmonitored, non-driver
        /// profiles. Other example wrappers retain their legacy verdict path.
        typed_origin: bool,
        /// Every operation the body calls: negctl membership. `op` (the
        /// first) stays the display/manifest attribution.
        ops: Vec<String>,
    }
    let typed_example_profile = !obs && !mixed_monitors && !has_post && !has_driver_binding;
    let mut examples: Vec<Ex> = Vec::new();
    for d in &file.declarations {
        if let Declaration::Example(ex) = d {
            let op = find_operation_in_expr(&ex.body, &op_names).ok_or_else(|| {
                unsupported(format!("example {} calls no operation", ex.name), ex.span)
            })?;
            let all_ops: Vec<String> = find_all_operations_in_expr(&ex.body, &op_names)
                .iter()
                .map(|s| s.to_string())
                .collect();
            let init_scope = role_by_op.values().find_map(|role| {
                (role.role == crate::binding::StateRole::Init
                    && role
                        .init_example
                        .as_ref()
                        .is_some_and(|identity| identity.name == ex.name)
                    && all_ops.iter().any(|called| called == &role.op))
                .then_some(role.op.as_str())
            });
            let init_scope_begin = init_scope.map_or_else(String::new, |op| {
                format!(
                    "    let _init_example_scope = mixed_begin_init_example({op:?}, {:?});\n",
                    ex.name
                )
            });
            let mut cx = Cx {
                binders: HashSet::new(),
                models: &models,
                ops: &ops,
                errors: &errors,
                allow_ops: true,
                widths: &mut widths,
                v1,
                ctors: &env.ctors,
                example_call_tracking: typed_example_profile.then(|| ex.name.to_string()),
                claim_call_tracking: None,
                metered: builds_sequences,
            };
            if mixed_monitors {
                let unroled_post_error = if role_enabled && has_post {
                    "        Err(p) if p.is::<PostViolation>() => post_failed(p),\n"
                } else {
                    ""
                };
                // Mixed monitors record soft failures without unwinding, so the
                // expression can finish and every applicable monitor can run.
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\npub fn example_{}(fault: Fault) -> bool {{\n    mixed_reset_case();\n{init_scope_begin}    let result = match catch_unwind(AssertUnwindSafe(|| {}.truthy())) {{\n        Ok(v) => v,\n{unroled_post_error}        Err(p) => obs_failed(p),\n    }};\n    result && !mixed_case_failed()\n}}\n\n",
                    ex.name,
                    emit(&ex.body, &mut cx)?,
                    init_scope_begin = init_scope_begin,
                );
            } else if obs {
                // An observed instance that the observer fails is a failed
                // example, not a panic (VER04j section 14.2 item 34).
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\npub fn example_{}(fault: Fault) -> bool {{\n    match catch_unwind(AssertUnwindSafe(|| {}.truthy())) {{\n        Ok(v) => v,\n        Err(p) => obs_failed(p),\n    }}\n}}\n\n",
                    ex.name,
                    emit(&ex.body, &mut cx)?
                );
            } else if has_post {
                // A call the monitor fails is a failed example, not a panic.
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\npub fn example_{}(fault: Fault) -> bool {{\n    match catch_unwind(AssertUnwindSafe(|| {}.truthy())) {{\n        Ok(v) => v,\n        Err(p) if p.is::<PostViolation>() => post_failed(p),\n        Err(p) => std::panic::resume_unwind(p),\n    }}\n}}\n\n",
                    ex.name,
                    emit(&ex.body, &mut cx)?
                );
            } else if typed_example_profile {
                // Preserve the existing public example's one expression
                // evaluation and raw unwind behavior. Negative controls call
                // the private value helper once and classify that same value.
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\nimpl V {{\n    fn __warrant_d202_example_after_adapter_{}(\n        actual_op: &str,\n        target_op: ::std::option::Option<&str>,\n        completed: &::std::cell::Cell<bool>,\n        value: V,\n    ) -> V {{\n        if target_op == ::std::option::Option::Some(actual_op) {{\n            completed.set(true);\n        }}\n        value\n    }}\n\n    fn __warrant_d202_example_eval_{}(\n        fault: Fault,\n        __warrant_d202_example_target_op: ::std::option::Option<&str>,\n        __warrant_d202_example_completed: &::std::cell::Cell<bool>,\n    ) -> V {{\n        {}\n    }}\n}}\n\n\
                     #[allow(unused_variables)]\npub fn example_{}(fault: Fault) -> bool {{\n    let completed = ::std::cell::Cell::new(false);\n    V::__warrant_d202_example_eval_{}(fault, ::std::option::Option::None, &completed).truthy()\n}}\n\n",
                    ex.name,
                    ex.name,
                    emit(&ex.body, &mut cx)?,
                    ex.name,
                    ex.name,
                );
            } else {
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\npub fn example_{}(fault: Fault) -> bool {{\n    {}.truthy()\n}}\n\n",
                    ex.name,
                    emit(&ex.body, &mut cx)?
                );
            }
            examples.push(Ex {
                name: ex.name.to_string(),
                op: op.to_string(),
                typed_origin: typed_example_profile,
                ops: all_ops,
            });
        }
    }
    let has_typed_example = examples.iter().any(|example| example.typed_origin);
    if has_typed_example {
        features.insert("d202_example");
    }

    // Claims.
    //
    // `name` is the label that ends up in ids, seeds and the manifest, `ident`
    // the Rust identifier the claim's functions are named after (they differ for
    // the synthesized `<op>/output-bound` claims of WX-H, section 14.2 item 32).
    struct Cl {
        name: String,
        ident: String,
        op: String,
        kind: ClaimKind,
        /// D202b's first typed-origin slice is limited to ordinary subject
        /// claims on exhaustive execution; other runner profiles stay legacy.
        typed_exhaustive: bool,
        /// Every operation the body calls: negctl membership.
        ops: Vec<String>,
    }
    enum Job<'f, 'a> {
        Real(&'f crate::codegen::ClassifiedClaim<'a>),
        OutputBound(&'f OpDecl<'a>),
        /// WX-G: the synthesized `<op>/post` suites of an operation with an
        /// `ensures` block (VER04k section 4.7).
        Post(&'f OpDecl<'a>),
    }
    /// One claim to generate: a written one, or a synthesized `output-bound`.
    struct Work<'f, 'a> {
        label: String,
        ident: String,
        binders: &'f [Parameter<'a>],
        cbody: Option<&'f Expression<'a>>,
        span: (usize, usize),
        op: String,
        ops: Vec<String>,
    }
    let mut jobs: Vec<Job<'_, '_>> = Vec::new();
    let classified_claims = classify_claims(file)?;
    for claim in &classified_claims {
        jobs.push(Job::Real(claim));
    }
    for o in &op_decls {
        if obs_ops.get(o.name).is_some_and(|b| b.output.is_some()) {
            jobs.push(Job::OutputBound(o));
        }
    }
    for o in &op_decls {
        if ensures_of.contains_key(o.name) {
            jobs.push(Job::Post(o));
        }
    }
    // WX-F (VER04k 3.7): `lengths=` hints by driven operation, for the
    // per-claim domain augmentation below.
    let driver_lengths: HashMap<&str, &[u64]> = manifest
        .bindings
        .iter()
        .filter_map(|(op, b)| {
            b.driver
                .as_ref()
                .and_then(|r| r.lengths.as_deref())
                .map(|ls| (op.as_str(), ls))
        })
        .collect();
    let mut claims: Vec<Cl> = Vec::new();
    for job in &jobs {
        let Work {
            label,
            ident,
            binders,
            cbody,
            span,
            op,
            ops: called_ops,
        } = match job {
            Job::Real(c) => Work {
                label: c.id.to_string(),
                ident: c.id.to_string(),
                binders: c.binders.as_slice(),
                cbody: Some(c.body),
                span: c.span,
                op: c.primary_op.clone().unwrap_or_default(),
                ops: c.operations.clone(),
            },
            Job::Post(o) => Work {
                label: format!("{}/post", o.name),
                ident: format!("{}_post", o.name),
                binders: o.params.as_slice(),
                cbody: None,
                span: o.span,
                op: o.name.to_string(),
                ops: vec![o.name.to_string()],
            },
            Job::OutputBound(o) => {
                if !o.static_params.is_empty() {
                    return Err(unsupported(
                        format!(
                            "operation `{}`: an `output` bound on an operation with static widths is not supported",
                            o.name
                        ),
                        o.span,
                    ));
                }
                Work {
                    label: format!("{}/output-bound", o.name),
                    ident: format!("{}_output_bound", o.name),
                    binders: o.params.as_slice(),
                    cbody: None,
                    span: o.span,
                    op: o.name.to_string(),
                    ops: vec![o.name.to_string()],
                }
            }
        };
        let claim_kind = match job {
            Job::Real(c) => c.kind,
            _ => ClaimKind::Subject,
        };
        let typed_exhaustive = matches!(job, Job::Real(_))
            && claim_kind == ClaimKind::Subject
            && !obs
            && !mixed_monitors
            && !has_post
            && !has_driver_binding
            && cbody.is_some();
        if typed_exhaustive {
            features.insert("d202_exh");
        }
        if claims.iter().any(|c| c.ident == ident) {
            return Err(unsupported(
                format!("generated claim name `{ident}` is already taken"),
                span,
            ));
        }
        let (mut tys, demoted) = resolve_claim_tys(
            binders,
            cbody,
            &env,
            v1,
            options.exhaustive_budget,
            &label,
            span,
        )?;
        if claim_kind == ClaimKind::Lemma {
            features.insert("lemma");
            let refusal = |reason: String| CodegenError {
                code: DiagnosticCode::W0706,
                kind: CodegenErrorKind::UnsupportedTarget(format!(
                    "model lemma `{label}` requires a complete, undemoted finite domain: {reason}"
                )),
                span,
            };
            if !demoted.is_empty() {
                return Err(refusal(
                    "budget demotion is not complete enumeration".into(),
                ));
            }
            if let Some(ty) = tys.iter().find(|ty| !lemma_domain_is_complete(ty)) {
                return Err(refusal(format!("sampled or edge-only binder type {ty:?}")));
            }
            let Some((raw_product, raw_bytes)) = claim_domain(&tys) else {
                return Err(refusal("raw pre-refinement domain size overflowed".into()));
            };
            if raw_product > options.exhaustive_budget || raw_bytes > DOMAIN_BYTES_BUDGET {
                return Err(refusal(format!(
                    "raw pre-refinement product {raw_product} or bytes {raw_bytes} exceeds the configured budget"
                )));
            }
        }
        // WX-F (VER04k 3.7): every `Bytes` binder of a claim calling a
        // driven operation with `lengths=` draws from the base domain plus
        // the fills. Several drivers union (sorted, deduplicated).
        // Synthesized jobs have no body; their one operation is the driver.
        let called: Vec<&str> = match cbody {
            Some(body) => find_all_operations_in_expr(body, &op_names),
            None => vec![op.as_str()],
        };
        // Union, sorted and deduplicated (`BTreeSet` iterates in order).
        let hinted: Vec<u64> = called
            .iter()
            .filter_map(|o| driver_lengths.get(o))
            .flat_map(|ls| ls.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        // WX-F (VER04k 3.7): `List<Bytes>` binders of a claim calling any
        // driven operation are marked for the re-chunking relation
        // (same bytes, new split). The mark changes nothing but pairing:
        // domains, sizes and draws delegate to `List<Bytes>` exactly.
        let calls_driver = called.iter().any(|o| {
            manifest
                .bindings
                .get(*o)
                .is_some_and(|b| b.driver.is_some())
        });
        if calls_driver {
            for t in tys.iter_mut() {
                if matches!(t, Ty::List(inner) if **inner == Ty::Bytes) {
                    *t = Ty::ListDriven;
                }
            }
        }
        if !hinted.is_empty() {
            for t in tys.iter_mut() {
                if *t == Ty::Bytes {
                    *t = Ty::BytesHinted(hinted.clone());
                }
            }
            // The fills count against the budgets with checked arithmetic.
            let over = match claim_domain(&tys) {
                Some((p, b)) => p > options.exhaustive_budget || b > DOMAIN_BYTES_BUDGET,
                None => true,
            };
            if over {
                return Err(CodegenError {
                    code: DiagnosticCode::W0706,
                    kind: CodegenErrorKind::UnsupportedTarget(format!(
                        "claim {label} exhaustive domain with lengths hints exceeds budget {} cases / {DOMAIN_BYTES_BUDGET} bytes",
                        options.exhaustive_budget
                    )),
                    span,
                });
            }
        }
        if tys.contains(&Ty::U8) {
            features.insert("u8");
        }
        let names_src: Vec<String> = binders.iter().map(|b| format!("\"{}\"", b.name)).collect();
        let demoted_src: Vec<String> = demoted
            .iter()
            .map(|(i, path)| {
                let mut name = binders[*i].name.to_string();
                for seg in path {
                    let _ = write!(name, ".{seg}");
                }
                format!("\"{name}\"")
            })
            .collect();
        let mut cx = Cx {
            binders: binders.iter().map(|p| p.name.to_string()).collect(),
            models: &models,
            ops: &ops,
            errors: &errors,
            allow_ops: claim_kind == ClaimKind::Subject,
            widths: &mut widths,
            v1,
            ctors: &env.ctors,
            example_call_tracking: None,
            claim_call_tracking: typed_exhaustive.then(|| ident.clone()),
            metered: builds_sequences,
        };
        let binds: String = binders
            .iter()
            .enumerate()
            .map(|(i, p)| format!("    let b_{} = env[{i}].clone();\n", p.name))
            .collect();
        let mut admit = String::from("true");
        // Admission predicates may use models only: an operation inside one
        // would be evaluated by the faulted adapter and so change which cases
        // a negative control admits.
        cx.allow_ops = false;
        // The same predicates under the claim instance's own meter: admission
        // is charged to the instance (VER04k 2.7, S0 E14).
        let mut charged_admit = String::from("true");
        for p in binders.iter() {
            if let Some(r) = &p.refinement {
                features.insert("refine");
                let _ = write!(admit, " && {}.truthy()", emit(r, &mut cx)?);
                if builds_sequences {
                    let _ = write!(charged_admit, " && {}.truthy()", emit_node(r, &mut cx)?);
                }
            }
        }
        cx.allow_ops = claim_kind == ClaimKind::Subject;
        let holds = match cbody {
            Some(cbody) if builds_sequences => format!(
                "Meter::run(|mt| {{ let _ = {charged_admit}; {} }})",
                emit_node(cbody, &mut cx)?
            ),
            Some(cbody) => emit(cbody, &mut cx)?,
            // The WX-H property (section 6.3): `size(op(args)) <= bound`.  The
            // bound is evaluated first, for every instance, so a bound that is
            // negative on the admitted domain fails even where the operation
            // answers `Err`.
            None if matches!(job, Job::Post(_)) => {
                // WX-G: the monitor inside `op_<op>` is the whole property.
                let args: Vec<String> = binders
                    .iter()
                    .map(|p| format!("b_{}.clone()", p.name))
                    .collect();
                format!(
                    "V::Bool({{ op_{op}(&[], &[{}], fault); true }})",
                    args.join(", ")
                )
            }
            None => {
                let args: Vec<String> = binders
                    .iter()
                    .map(|p| format!("b_{}.clone()", p.name))
                    .collect();
                if b1_mixed_monitors {
                    format!(
                        "V::Bool(mixed_output_suite(\"{op}\", || op_{op}_output(env), |call_index| op_{op}_mixed_invoke(&[], &[{}], fault, call_index)))",
                        args.join(", ")
                    )
                } else {
                    format!(
                        "V::Bool({{ let bound = op_{op}_output(env); obs_output_ok(op_{op}(&[], &[{}], fault), bound) }})",
                        args.join(", ")
                    )
                }
            }
        };
        let tys_src: Vec<String> = tys.iter().map(|t| t.rust()).collect();
        if v1 {
            let _ = write!(
                body,
                "const CLAIM_{up}_NAMES: &[&str] = &[{names}];\n\n\
                 const CLAIM_{up}_DEMOTED: &[&str] = &[{dem}];\n\n",
                up = ident.to_uppercase(),
                names = names_src.join(", "),
                dem = demoted_src.join(", "),
            );
        }
        let up = ident.to_uppercase();
        let n = ident.as_str();
        let _ = write!(
            body,
            "const CLAIM_{up}_TYS: &[Ty] = &[{}];\n\n",
            tys_src.join(", ")
        );
        let _ = write!(
            body,
            "#[allow(unused_variables)]\nfn claim_{n}_admit(env: &[V]) -> bool {{\n{binds}    {admit}\n}}\n\n"
        );
        // WX-H: an instance the observer fails is a false claim, not a panic.
        let obs_arm = if obs {
            "        Err(p) if p.is::<ObsFailure>() => obs_failed(p),\n"
        } else if has_post {
            "        Err(p) if p.is::<PostViolation>() => post_failed(p),\n"
        } else {
            ""
        };
        let typed_exh_case = if typed_exhaustive {
            let call_tracker = format!(
                "#[allow(unused_variables)]\nimpl V {{\n    fn __warrant_d202_claim_after_adapter_{n}(\n        actual_op: &str,\n        target_op: ::std::option::Option<&str>,\n        completed: &::std::cell::Cell<bool>,\n        value: V,\n    ) -> V {{\n        if target_op == ::std::option::Option::Some(actual_op) {{\n            completed.set(true);\n        }}\n        value\n    }}\n}}\n\n"
            );
            let evaluate = if comp {
                format!(
                    "match catch_unwind(AssertUnwindSafe(|| {holds})) {{\n        Ok(V::Bool(true)) => CaseEvaluation::Satisfied,\n        Ok(V::Bool(false)) => CaseEvaluation::Refuted,\n        Ok(_non_bool) => CaseEvaluation::Unavailable,\n        Err(p) if p.is::<Unreachable>() => {{ count_unreach(); CaseEvaluation::Skipped }},\n        Err(p) => std::panic::resume_unwind(p),\n    }}"
                )
            } else {
                format!(
                    "match {holds} {{\n        V::Bool(true) => CaseEvaluation::Satisfied,\n        V::Bool(false) => CaseEvaluation::Refuted,\n        _ => CaseEvaluation::Unavailable,\n    }}"
                )
            };
            format!(
                "{call_tracker}#[allow(unused_variables)]\nimpl V {{\n    fn __warrant_d202_claim_eval_{n}(env: &[V], fault: Fault, __warrant_d202_claim_target_op: ::std::option::Option<&str>) -> CaseEvaluation {{\n        let __warrant_d202_claim_completed = ::std::cell::Cell::new(false);\n{binds}        let result = {evaluate};\n        if __warrant_d202_claim_target_op.is_some() && result == CaseEvaluation::Refuted && !__warrant_d202_claim_completed.get() {{\n            CaseEvaluation::Unavailable\n        }} else {{\n            result\n        }}\n    }}\n}}\n\n\
                 fn claim_{n}_exh_case(env: &[V], fault: Fault) -> CaseEvaluation {{\n    V::__warrant_d202_claim_eval_{n}(env, fault, ::std::option::Option::None)\n}}\n\n"
            )
        } else {
            String::new()
        };
        let monitored = if has_post {
            "    s.monitored = take_post_calls();\n"
        } else {
            ""
        };
        let reset_monitored = if has_post {
            "    take_post_calls();\n"
        } else {
            ""
        };
        let lemma_zero_guard = if claim_kind == ClaimKind::Lemma {
            "    if s.cases == 0 && s.discarded > 0 && matches!(&v, Verdict::Fail { failure_id, .. } if *failure_id == \"property-exhausted\") {\n        return (Verdict::fail(\"property-exhausted\", \"W0601: model lemma refinement admitted no case\"), s);\n    }\n"
        } else {
            ""
        };
        if comp {
            // A value a host integer cannot hold raises `Unreachable`: the case
            // is skipped and counted, never narrowed (VER04j section 4.6).
            if typed_exhaustive {
                body.push_str(&typed_exh_case);
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\nfn claim_{n}_holds(env: &[V], fault: Fault) -> bool {{\n    claim_{n}_exh_case(env, fault).positive()\n}}\n\n"
                );
            } else if mixed_monitors {
                let _ = write!(
                    body,
                    "#[allow(unused_variables, unused_mut)]\nfn claim_{n}_holds(env: &[V], fault: Fault) -> bool {{\n{binds}    mixed_reset_case();\n    let result = match catch_unwind(AssertUnwindSafe(|| {holds}.truthy())) {{\n        Ok(v) => v,\n        Err(p) if p.is::<Unreachable>() => {{\n            count_unreach();\n            true\n        }}\n{obs_arm}        Err(p) => std::panic::resume_unwind(p),\n    }};\n    result && !mixed_case_failed()\n}}\n\n"
                );
            } else {
                let _ = write!(
                    body,
                    "#[allow(unused_variables, unused_mut)]\nfn claim_{n}_holds(env: &[V], fault: Fault) -> bool {{\n{binds}    match catch_unwind(AssertUnwindSafe(|| {holds}.truthy())) {{\n        Ok(v) => v,\n        Err(p) if p.is::<Unreachable>() => {{\n            count_unreach();\n            true\n        }}\n{obs_arm}        Err(p) => std::panic::resume_unwind(p),\n    }}\n}}\n\n"
                );
            }
            if typed_exhaustive {
                let reset = if comp { "    take_unreach();\n" } else { "" };
                let finish = if comp {
                    "    s.unreachable = take_unreach();\n"
                } else {
                    ""
                };
                let _ = write!(
                    body,
                    "fn exh_{n}_member(target_op: ::std::option::Option<&'static str>, fault: Fault) -> (Verdict, Stats, MemberDetection) {{\n{reset}    let (v, mut s, detection) = exhaustive_core(CLAIM_{up}_TYS, claim_{n}_admit, |env, case_fault| V::__warrant_d202_claim_eval_{n}(env, case_fault, target_op), fault);\n{finish}    (v, s, detection)\n}}\n\n\
                     pub fn exh_{n}(fault: Fault) -> (Verdict, Stats) {{\n    let (v, s, _) = exh_{n}_member(::std::option::Option::None, fault);\n    (v, s)\n}}\n\n"
                );
            } else {
                let _ = write!(
                    body,
                    "pub fn exh_{n}(fault: Fault) -> (Verdict, Stats) {{\n    take_unreach();\n{reset_monitored}    let (v, mut s) = exhaustive(CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault);\n    s.unreachable = take_unreach();\n{monitored}{lemma_zero_guard}    (v, s)\n}}\n\n"
                );
            }
            if claim_kind == ClaimKind::Subject {
                if typed_exhaustive {
                    let reset = if comp { "    take_unreach();\n" } else { "" };
                    let finish = if comp { "    s.unreachable = take_unreach();\n" } else { "" };
                    let _ = write!(
                        body,
                        "fn prop_{n}_member(target_op: ::std::option::Option<&'static str>, fault: Fault) -> (Verdict, Stats, MemberDetection) {{\n{reset}    let (v, mut s, detection) = property_member(\"claim/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, |env, case_fault| V::__warrant_d202_claim_eval_{n}(env, case_fault, target_op), fault);\n{finish}    (v, s, detection)\n}}\n\n\
                         pub fn prop_{n}(fault: Fault) -> (Verdict, Stats) {{\n    let (v, s, _) = prop_{n}_member(::std::option::Option::None, fault);\n    (v, s)\n}}\n\n\
                         fn fuz_{n}_member(target_op: ::std::option::Option<&'static str>, fault: Fault, iterations: u64) -> (Verdict, Stats, MemberDetection) {{\n{reset}    let (v, mut s, detection) = fuzz_claim_member(\"fuzz/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, |env, case_fault| V::__warrant_d202_claim_eval_{n}(env, case_fault, target_op), fault, iterations);\n{finish}    (v, s, detection)\n}}\n\n\
                         pub fn fuz_{n}(fault: Fault, iterations: u64) -> (Verdict, Stats) {{\n    let (v, s, _) = fuz_{n}_member(::std::option::Option::None, fault, iterations);\n    (v, s)\n}}\n\n"
                    );
                } else {
                    let _ = write!(
                        body,
                        "pub fn prop_{n}(fault: Fault) -> (Verdict, Stats) {{\n    take_unreach();\n{reset_monitored}    let (v, mut s) = property(\"claim/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault);\n    s.unreachable = take_unreach();\n{monitored}    (v, s)\n}}\n\n\
                         pub fn fuz_{n}(fault: Fault, iterations: u64) -> (Verdict, Stats) {{\n    take_unreach();\n{reset_monitored}    let (v, mut s) = fuzz_claim(\"fuzz/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault, iterations);\n    s.unreachable = take_unreach();\n{monitored}    (v, s)\n}}\n\n"
                    );
                }
            }
        } else {
            let holds_fn = if obs {
                format!(
                    "    match catch_unwind(AssertUnwindSafe(|| {holds}.truthy())) {{\n        Ok(v) => v,\n        Err(p) => obs_failed(p),\n    }}"
                )
            } else {
                format!("    {holds}.truthy()")
            };
            if typed_exhaustive {
                body.push_str(&typed_exh_case);
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\nfn claim_{n}_holds(env: &[V], fault: Fault) -> bool {{\n    claim_{n}_exh_case(env, fault).positive()\n}}\n\n"
                );
            } else {
                let _ = write!(
                    body,
                    "#[allow(unused_variables)]\nfn claim_{n}_holds(env: &[V], fault: Fault) -> bool {{\n{binds}{holds_fn}\n}}\n\n"
                );
            }
            let exhaustive_fn = if typed_exhaustive {
                format!(
                        "fn exh_{n}_member(target_op: ::std::option::Option<&'static str>, fault: Fault) -> (Verdict, Stats, MemberDetection) {{\n    let (v, s, detection) = exhaustive_core(CLAIM_{up}_TYS, claim_{n}_admit, |env, case_fault| V::__warrant_d202_claim_eval_{n}(env, case_fault, target_op), fault);\n    (v, s, detection)\n}}\n\n\
                     pub fn exh_{n}(fault: Fault) -> (Verdict, Stats) {{\n    let (v, s, _) = exh_{n}_member(::std::option::Option::None, fault);\n    (v, s)\n}}\n\n"
                )
            } else if claim_kind == ClaimKind::Lemma {
                format!(
                    "pub fn exh_{n}(fault: Fault) -> (Verdict, Stats) {{\n    let (v, s) = exhaustive(CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault);\n{lemma_zero_guard}    (v, s)\n}}\n\n"
                )
            } else {
                format!(
                    "pub fn exh_{n}(fault: Fault) -> (Verdict, Stats) {{\n    exhaustive(CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault)\n}}\n\n"
                )
            };
            body.push_str(&exhaustive_fn);
            if claim_kind == ClaimKind::Subject {
                if typed_exhaustive {
                    let _ = write!(
                        body,
                        "fn prop_{n}_member(target_op: ::std::option::Option<&'static str>, fault: Fault) -> (Verdict, Stats, MemberDetection) {{\n    property_member(\"claim/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, |env, case_fault| V::__warrant_d202_claim_eval_{n}(env, case_fault, target_op), fault)\n}}\n\n\
                         pub fn prop_{n}(fault: Fault) -> (Verdict, Stats) {{\n    let (v, s, _) = prop_{n}_member(::std::option::Option::None, fault);\n    (v, s)\n}}\n\n\
                         fn fuz_{n}_member(target_op: ::std::option::Option<&'static str>, fault: Fault, iterations: u64) -> (Verdict, Stats, MemberDetection) {{\n    fuzz_claim_member(\"fuzz/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, |env, case_fault| V::__warrant_d202_claim_eval_{n}(env, case_fault, target_op), fault, iterations)\n}}\n\n\
                         pub fn fuz_{n}(fault: Fault, iterations: u64) -> (Verdict, Stats) {{\n    let (v, s, _) = fuz_{n}_member(::std::option::Option::None, fault, iterations);\n    (v, s)\n}}\n\n"
                    );
                } else {
                    let _ = write!(
                        body,
                        "pub fn prop_{n}(fault: Fault) -> (Verdict, Stats) {{\n    property(\"claim/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault)\n}}\n\n\
                         pub fn fuz_{n}(fault: Fault, iterations: u64) -> (Verdict, Stats) {{\n    fuzz_claim(\"fuzz/{module}/{label}\", CLAIM_{up}_TYS, claim_{n}_admit, claim_{n}_holds, fault, iterations)\n}}\n\n"
                    );
                }
            }
        }
        claims.push(Cl {
            name: label,
            ident,
            op,
            kind: claim_kind,
            typed_exhaustive,
            ops: called_ops,
        });
    }
    if claims.is_empty() {
        return Err(unsupported(
            "document has no claims to generate evidence for",
            file.span,
        ));
    }
    let has_typed_exhaustive = claims.iter().any(|claim| claim.typed_exhaustive);

    // WX-E: one function per table (the embedded copy, its pin, its columns,
    // and `holds` as a function of one row).
    struct Tb {
        name: String,
        op: String,
        ops: Vec<String>,
    }
    let mut tabs: Vec<Tb> = Vec::new();
    for (v, t, tys) in &table_decls {
        let op = find_operation_in_expr(&v.holds, &op_names)
            .ok_or_else(|| unsupported(format!("table {} calls no operation", v.name), v.span))?;
        let all_ops: Vec<String> = find_all_operations_in_expr(&v.holds, &op_names)
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut cx = Cx {
            binders: v.columns.iter().map(|c| c.name.to_string()).collect(),
            models: &models,
            ops: &ops,
            errors: &errors,
            allow_ops: true,
            widths: &mut widths,
            v1,
            ctors: &env.ctors,
            example_call_tracking: None,
            claim_call_tracking: None,
            metered: builds_sequences,
        };
        let holds = emit(&v.holds, &mut cx)?;
        let binds: String = v
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| format!("    let b_{} = env[{i}].clone();\n", c.name))
            .collect();
        let cols: Vec<String> = v
            .columns
            .iter()
            .zip(tys)
            .map(|(c, ty)| format!("(\"{}\", {})", c.name, ty.rust()))
            .collect();
        let obs_arm = if obs {
            "        Err(p) if p.is::<ObsFailure>() => obs_failed(p),\n"
        } else {
            ""
        };
        let mixed_table_body = if mixed_monitors {
            format!(
                "    mixed_reset_case();\n    let result = match catch_unwind(AssertUnwindSafe(|| {holds}.truthy())) {{\n        Ok(v) => v,\n{obs_arm}        Err(_) => false,\n    }};\n    result && !mixed_case_failed()\n"
            )
        } else {
            format!(
                "    match catch_unwind(AssertUnwindSafe(|| {holds}.truthy())) {{\n        Ok(v) => v,\n{obs_arm}        Err(_) => false,\n    }}\n"
            )
        };
        let (n, up) = (v.name, v.name.to_uppercase());
        let _ = write!(
            body,
            "const TABLE_{up}_BYTES: &[u8] = include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{dir}/{n}.tfv\"));\n\
             const TABLE_{up}_SHA256: &str = \"{sha}\";\n\
             const TABLE_{up}_ROWS: usize = {rows};\n\
             const TABLE_{up}_COLUMNS: &[(&str, Ty)] = &[{cols}];\n\n\
             #[allow(unused_variables, unused_mut)]\nfn table_{n}_holds(env: &[V], fault: Fault) -> bool {{\n{binds}{mixed_table_body}}}\n\n\
             pub fn tab_{n}(fault: Fault) -> (Verdict, TableStats) {{\n    run_table(\"{n}\", TABLE_{up}_BYTES, TABLE_{up}_SHA256, TABLE_{up}_ROWS, TABLE_{up}_COLUMNS, table_{n}_holds, fault)\n}}\n\n",
            dir = table_set.dir,
            sha = t.sha256,
            rows = t.rows.len(),
            cols = cols.join(", "),
            mixed_table_body = mixed_table_body,
        );
        tabs.push(Tb {
            name: v.name.to_string(),
            op: op.to_string(),
            ops: all_ops,
        });
    }

    // WX-H: the `heap` and `output` rows as functions of the call's arguments.
    for (opn, rows) in &obs_ops {
        let decl = op_decls
            .iter()
            .find(|o| o.name == *opn)
            .expect("checked above");
        for (metric, expr) in [("heap", rows.heap), ("output", rows.output)] {
            let Some(expr) = expr else { continue };
            let mut cx = Cx {
                binders: decl.params.iter().map(|p| p.name.to_string()).collect(),
                models: &models,
                ops: &ops,
                errors: &errors,
                // A bound is a function of the arguments: it may call models
                // but never the operation it bounds.
                allow_ops: false,
                widths: &mut widths,
                v1,
                ctors: &env.ctors,
                example_call_tracking: None,
                claim_call_tracking: None,
                metered: builds_sequences,
            };
            let binds: String = decl
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| format!("        let b_{} = args[{i}].clone();\n", p.name))
                .collect();
            let _ = write!(
                body,
                "#[allow(unused_variables)]\nfn op_{opn}_{metric}(args: &[V]) -> i128 {{\n    obs_bound(\"{metric} bound of `{opn}`\", || {{\n{binds}        {}\n    }})\n}}\n\n",
                emit(expr, &mut cx)?
            );
        }
    }

    // WX-A: the position of a record field, looked up by name at run time (the
    // translator has no static types, so `r.f` is resolved dynamically).
    if comp {
        body.push_str("#[allow(unused_variables)]\nfn field_pos(ty: &str, f: &str) -> usize {\n    match (ty, f) {\n");
        for (ty, fields) in &env.fields {
            for (i, f) in fields.iter().enumerate() {
                let _ = writeln!(body, "        (\"{ty}\", \"{f}\") => {i},");
            }
        }
        body.push_str("        _ => panic!(\"no such field\"),\n    }\n}\n\n");
    }
    if builds_sequences {
        body.push_str(&meter_name_tables(&env));
    }

    // Adapters (after expression translation so fixed widths are known).
    let mut shapes: BTreeMap<String, Shape> = BTreeMap::new();
    // The faults each operation is attacked with, as (name, Rust variant).
    let mut op_faults: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut used_faults: BTreeSet<String> = BTreeSet::new();
    let mut adapters = String::new();
    for op in &op_decls {
        let binding = &manifest.bindings[op.name];
        let mixed_role = role_by_op.get(op.name).copied();
        let selected_init = mixed_role.filter(|role| {
            role.role == crate::binding::StateRole::Init && role.init_example.is_some()
        });
        let mut role_init_admission_fn = String::new();
        if selected_init.is_some() {
            let mut init_cx = Cx {
                binders: op
                    .params
                    .iter()
                    .map(|param| param.name.to_string())
                    .collect(),
                models: &models,
                ops: &ops,
                errors: &errors,
                allow_ops: false,
                widths: &mut widths,
                v1,
                ctors: &env.ctors,
                example_call_tracking: None,
                claim_call_tracking: None,
                metered: builds_sequences,
            };
            let binds: String = op
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    format!("    let b_{} = args[{index}].clone();\n", param.name)
                })
                .collect();
            let refinements: Vec<String> = op
                .params
                .iter()
                .filter_map(|param| param.refinement.as_ref())
                .map(|refinement| emit(refinement, &mut init_cx))
                .collect::<Result<_, _>>()?;
            let admitted = if refinements.is_empty() {
                "true".to_string()
            } else {
                format!(
                    "catch_unwind(AssertUnwindSafe(|| {})){}",
                    refinements
                        .iter()
                        .map(|expr| format!("({expr}).truthy()"))
                        .collect::<Vec<_>>()
                        .join(" && "),
                    // An exhausted meter is never a rejection (S0 E14).
                    if builds_sequences {
                        ".unwrap_or_else(|p| if p.is::<ModelBudgetExhausted>() { std::panic::resume_unwind(p) } else { false })"
                    } else {
                        ".unwrap_or(false)"
                    }
                )
            };
            role_init_admission_fn = format!(
                "#[allow(unused_variables)]\nfn op_{}_role_init_admitted(args: &[V]) -> bool {{\n{binds}    {admitted}\n}}\n\n",
                op.name,
            );
        }
        // WX-F slice 4: driven operations generate a driver adapter. Both
        // fields set, or neither, is refused (the entry gate catches these
        // first; this is defense in depth for direct callers).
        match (&binding.export, &binding.driver) {
            (Some(_), Some(_)) => {
                return Err(CodegenError {
                    code: DiagnosticCode::W0704,
                    kind: CodegenErrorKind::MissingBinding(format!(
                        "operation `{}` has both export= and driver",
                        op.name
                    )),
                    span: op.span,
                });
            }
            (None, None) => {
                return Err(CodegenError {
                    code: DiagnosticCode::W0704,
                    kind: CodegenErrorKind::MissingBinding(format!(
                        "operation `{}` has neither export= nor driver",
                        op.name
                    )),
                    span: op.span,
                });
            }
            _ => {}
        }
        let shape = if binding.driver.is_some() {
            Shape::Driver
        } else {
            shape_of(op, v1, &env)?
        };
        validate_fault_shape_eligibility(op, shape, binding)?;
        // Export path only from here in the non-driver arms; the driver
        // branch below carries its record instead.
        let export = binding.export.as_deref().unwrap_or_default();
        let adapters_before = adapters.len();
        // WX-H: the numeric parameter an `output` row mentions is the limit the
        // four limit faults rewrite (VER04j section 14.2 item 36).
        let limit = match obs_ops.get(op.name).and_then(|r| r.output) {
            Some(expr) => limit_param(op, expr, v1, &env)?,
            None => None,
        };
        let empty = BTreeSet::new();
        let err_case = binding
            .error_normalization
            .as_ref()
            .map(|n| n.error_case.as_str());
        // WX-G: the post-state faults need an `inout` parameter to rewrite.
        if shape == Shape::Driver {
            // A driven `inout` operation has unspecified semantics (VER04k
            // covers drivers and post-states separately); refuse explicitly
            // rather than emitting an adapter that drops post-states.
            if op.params.iter().any(|p| p.inout) {
                return Err(CodegenError {
                    code: DiagnosticCode::W0704,
                    kind: CodegenErrorKind::UnsupportedTarget(format!(
                        "operation `{}` combines a driver with inout parameters",
                        op.name
                    )),
                    span: op.span,
                });
            }
            let record = binding.driver.as_ref().expect("driver shape has a record");
            features.insert("scoped");
            features.insert("driver");
            let mut list = Vec::new();
            for f in &binding.negative_controls {
                let variant = fault_variant(f).ok_or_else(|| {
                    unsupported(format!("unknown fault `{f}` for `{}`", op.name), op.span)
                })?;
                list.push((f.clone(), format!("Fault::{variant}")));
            }
            op_faults.insert(op.name.to_string(), list);
            adapters.push_str(&driver_gen::driver_adapter(
                op,
                &env,
                record,
                err_case,
                &binding.negative_controls,
                options,
                obs_ops.contains_key(op.name),
            )?);
        } else if shape == Shape::Inout {
            features.insert("scoped");
            adapters.push_str(&inout::inout_adapter(
                op,
                &env,
                export,
                err_case,
                &binding.negative_controls,
                options,
            )?);
            let mut list = Vec::new();
            for f in &binding.negative_controls {
                let variant = fault_variant(f).ok_or_else(|| {
                    unsupported(format!("unknown fault `{f}` for `{}`", op.name), op.span)
                })?;
                list.push((f.clone(), format!("Fault::{variant}")));
            }
            op_faults.insert(op.name.to_string(), list);
        } else if shape == Shape::Composite {
            features.insert("scoped");
            if binding
                .negative_controls
                .iter()
                .any(|f| f == "flip-result-bit")
                && flips_fixed_result(op, &env)
            {
                features.insert("fixedfault");
            }
            adapters.push_str(&composite_adapter(
                op,
                CompositeTypeContext {
                    checked_op: checked.and_then(|module| module.operations.get(op.name)),
                    env: &env,
                },
                export,
                err_case,
                &binding.negative_controls,
                options,
                limit,
            )?);
            let mut list = Vec::new();
            for f in &binding.negative_controls {
                let variant = fault_variant(f).ok_or_else(|| {
                    unsupported(format!("unknown fault `{f}` for `{}`", op.name), op.span)
                })?;
                list.push((f.clone(), format!("Fault::{variant}")));
            }
            op_faults.insert(op.name.to_string(), list);
        } else if let Shape::ScalarV1(ret) = shape {
            features.insert("scoped");
            adapters.push_str(&scalar_adapter_v1(
                op,
                ret,
                export,
                err_case,
                &binding.negative_controls,
                options,
            )?);
            let mut list = Vec::new();
            for f in &binding.negative_controls {
                let variant = fault_variant(f).ok_or_else(|| {
                    unsupported(format!("unknown fault `{f}` for `{}`", op.name), op.span)
                })?;
                list.push((f.clone(), format!("Fault::{variant}")));
            }
            op_faults.insert(op.name.to_string(), list);
        } else if let Shape::Scalar { fallible } = shape {
            features.insert("scoped");
            adapters.push_str(&scalar_adapter(
                op,
                fallible,
                export,
                err_case,
                &binding.negative_controls,
                options,
            )?);
            let mut list = Vec::new();
            for f in &binding.negative_controls {
                let variant = fault_variant(f).ok_or_else(|| {
                    unsupported(format!("unknown fault `{f}` for `{}`", op.name), op.span)
                })?;
                list.push((f.clone(), format!("Fault::{variant}")));
            }
            op_faults.insert(op.name.to_string(), list);
        } else {
            adapters.push_str(&adapter(
                op,
                shape,
                export,
                err_case,
                widths.get(op.name).unwrap_or(&empty),
            )?);
            op_faults.insert(
                op.name.to_string(),
                shape
                    .faults()
                    .iter()
                    .map(|(n, v)| (n.to_string(), v.to_string()))
                    .collect(),
            );
        }
        let mixed_obs = mixed_monitors.then(|| obs_ops.get(op.name)).flatten();
        let mixed_post = (b1_mixed_monitors || role_by_op.contains_key(op.name))
            && ensures_of.contains_key(op.name);
        if mixed_monitors && (mixed_obs.is_some() || mixed_post || mixed_role.is_some()) {
            let emitted = adapters.split_off(adapters_before);
            let from = format!("fn op_{}(", op.name);
            let raw_name = format!("op_{}_mixed_raw", op.name);
            let to = format!("fn {raw_name}(");
            if !emitted.contains(&from) {
                return Err(unsupported(
                    format!(
                        "operation `{}` has no adapter for mixed monitoring",
                        op.name
                    ),
                    op.span,
                ));
            }
            let emitted = if mixed_obs.is_some() && shape != Shape::Driver {
                scope_export_calls(&emitted, export).ok_or_else(|| {
                    unsupported(
                        format!(
                            "the adapter of `{}` has no call of `{}` to observe",
                            op.name, export
                        ),
                        op.span,
                    )
                })?
            } else {
                emitted
            };
            adapters.push_str(&emitted.replacen(&from, &to, 1));
            let mut core = raw_name.clone();
            if let Some(rows) = mixed_obs {
                let observed_name = format!("op_{}_mixed_observed", op.name);
                let resolve = if shape.scoped() {
                    format!("    let fault = fault_for(\"{}\", fault);\n", op.name)
                } else {
                    String::new()
                };
                let heap = if rows.heap.is_some() {
                    format!(
                        "    let heap = Some(match catch_unwind(AssertUnwindSafe(|| op_{}_heap(args))) {{ Ok(bound) => bound, Err(payload) => mixed_raise_obs_failure(\"{}\", call_index, \"heap-bound-preflight\", payload), }});\n",
                        op.name, op.name
                    )
                } else {
                    "    let heap: Option<i128> = None;\n".to_string()
                };
                let _ = writeln!(
                    adapters,
                    "#[allow(unused_variables)]\nfn {observed_name}(w: &[u64], args: &[V], fault: Fault, call_index: u64) -> V {{\n{resolve}{heap}    let (w, a) = (w.to_vec(), args.to_vec());\n    obs_observe_mixed(\"{}\", call_index, heap, move || {raw_name}(&w, &a, fault))\n}}\n",
                    op.name,
                );
                core = observed_name;
            }
            let core_call = if mixed_obs.is_some() {
                format!("{core}(w, args, fault, call_index)")
            } else {
                format!("{core}(w, args, fault)")
            };
            let init_probe = if selected_init.is_some() && !mixed_post {
                format!(
                    "    let role_init_admitted = mixed_init_example_active(\"{}\") && op_{}_role_init_admitted(args);\n",
                    op.name, op.name,
                )
            } else {
                String::new()
            };
            let init_credit = if selected_init.is_some() {
                format!(
                    " if mixed_init_example_active(\"{}\") && role_init_admitted {{ mixed_init_admitted_completed(\"{}\"); }}",
                    op.name, op.name
                )
            } else {
                String::new()
            };
            let post_completion = if selected_init.is_some() {
                format!(
                    "let role_init_admitted = post_{}(args, &value, call_index);{init_credit}",
                    op.name
                )
            } else {
                format!("post_{}(args, &value, call_index);", op.name)
            };
            let invoke_name = format!("op_{}_mixed_invoke", op.name);
            if mixed_post {
                let _ = writeln!(
                    adapters,
                    "#[allow(unused_variables)]\nfn {invoke_name}(w: &[u64], args: &[V], fault: Fault, call_index: u64) -> V {{\n{init_probe}    match catch_unwind(AssertUnwindSafe(|| {core_call})) {{\n        Ok(value) => {{ mixed_complete(\"{}\"); {post_completion} value }},\n        Err(payload) => mixed_unwind(\"{}\", call_index, payload),\n    }}\n}}\n\n#[allow(unused_variables)]\nfn op_{}(w: &[u64], args: &[V], fault: Fault) -> V {{\n    let call_index = mixed_attempt(\"{}\");\n    {invoke_name}(w, args, fault, call_index)\n}}\n",
                    op.name, op.name, op.name, op.name,
                );
            } else {
                let _ = writeln!(
                    adapters,
                    "#[allow(unused_variables)]\nfn {invoke_name}(w: &[u64], args: &[V], fault: Fault, call_index: u64) -> V {{\n{init_probe}    match catch_unwind(AssertUnwindSafe(|| {core_call})) {{\n        Ok(value) => {{ mixed_complete(\"{}\");{init_credit} value }},\n        Err(payload) => mixed_unwind(\"{}\", call_index, payload),\n    }}\n}}\n\n#[allow(unused_variables)]\nfn op_{}(w: &[u64], args: &[V], fault: Fault) -> V {{\n    let call_index = mixed_attempt(\"{}\");\n    {invoke_name}(w, args, fault, call_index)\n}}\n",
                    op.name, op.name, op.name, op.name,
                );
            }
        } else if let Some(rows) = obs_ops.get(op.name) {
            // The adapter just emitted becomes `op_<n>_raw`; `op_<n>` runs it on
            // the observer worker inside an allocation window and compares the
            // peak with the `heap` row (VER04j section 6.3).
            let emitted = adapters.split_off(adapters_before);
            let from = format!("fn op_{}(", op.name);
            let to = format!("fn op_{}_raw(", op.name);
            if !emitted.contains(&from) {
                return Err(unsupported(
                    format!("operation `{}` has no observable adapter", op.name),
                    op.span,
                ));
            }
            // VOS-D063: only the export call is inside the allocation window.
            // Drivers emit their own window around the whole drive instead.
            let emitted = if shape == Shape::Driver {
                emitted
            } else {
                scope_export_calls(&emitted, export).ok_or_else(|| {
                    unsupported(
                        format!(
                            "the adapter of `{}` has no call of `{}` to observe",
                            op.name, export
                        ),
                        op.span,
                    )
                })?
            };
            adapters.push_str(&emitted.replacen(&from, &to, 1));
            let n = op.name;
            let resolve = if shape.scoped() {
                format!("    let fault = fault_for(\"{n}\", fault);\n")
            } else {
                String::new()
            };
            let heap = if rows.heap.is_some() {
                format!("    let heap = Some(op_{n}_heap(args));\n")
            } else {
                "    let heap: Option<i128> = None;\n".to_string()
            };
            let _ = write!(
                adapters,
                "#[allow(unused_variables)]\nfn op_{n}(w: &[u64], args: &[V], fault: Fault) -> V {{\n{resolve}{heap}    let (w, a) = (w.to_vec(), args.to_vec());\n    obs_observe(\"{n}\", heap, move || op_{n}_raw(&w, &a, fault))\n}}\n\n"
            );
        }
        if ensures_of.contains_key(op.name)
            && !(b1_mixed_monitors || role_by_op.contains_key(op.name))
        {
            // WX-G: every call of a monitored operation goes through the wrapper.
            let emitted = adapters.split_off(adapters_before);
            let from = format!("fn op_{}(", op.name);
            let to = format!("fn op_{}_core(", op.name);
            if !emitted.contains(&from) {
                return Err(unsupported(
                    format!("operation `{}` has no adapter to monitor", op.name),
                    op.span,
                ));
            }
            adapters.push_str(&emitted.replacen(&from, &to, 1));
            adapters.push_str(&inout::post_wrapper(op.name));
        }
        adapters.push_str(&role_init_admission_fn);
        for (n, _) in &op_faults[op.name] {
            used_faults.insert(n.clone());
        }
        shapes.insert(op.name.to_string(), shape);
    }

    adapters.push_str(&inout::fault_helpers(&used_faults));
    if has_post {
        let rows: Vec<String> = post_rows
            .iter()
            .map(|(op, n)| format!("(\"{op}\", {n})"))
            .collect();
        let _ = write!(
            adapters,
            "/// The number of `ensures` rows of each monitored operation (VER04k section 4.7).\nconst POST_ROWS: &[(&str, u64)] = &[{}];\n\n",
            rows.join(", ")
        );
    }
    if mixed_monitors {
        let monitored: Vec<String> = op_decls
            .iter()
            .filter_map(|op| {
                let observed = obs_ops.get(op.name);
                let post = ensures_of.get(op.name);
                (observed.is_some() || post.is_some() || role_by_op.contains_key(op.name)).then(
                    || {
                        format!(
                            "(\"{}\", {}, {}, {}, {})",
                            op.name,
                            observed.is_some(),
                            observed.is_some_and(|rows| rows.heap.is_some()),
                            post.map_or(0, |ensures| ensures.rows.len()),
                            observed.is_some_and(|rows| rows.output.is_some()),
                        )
                    },
                )
            })
            .collect();
        let _ = writeln!(
            adapters,
            "/// Operations covered by the mixed WX-G/WX-H telemetry profile.\nconst MIXED_OPS: &[(&str, bool, bool, u64, bool)] = &[{}];\n",
            monitored.join(", "),
        );
    }
    if role_enabled {
        let static_roles: Vec<String> =
            state_roles
                .iter()
                .map(|role| {
                    let optional = |value: Option<&str>| {
                        value.map_or_else(|| "None".to_string(), |value| format!("Some({value:?})"))
                    };
                    let closure_row = role
                        .closure
                        .as_ref()
                        .map_or_else(|| "None".to_string(), |row| format!("Some({})", row.row));
                    let closure_sha = optional(
                        role.closure
                            .as_ref()
                            .map(|row| row.expression_sha256.as_str()),
                    );
                    let init = optional(
                        role.init_example
                            .as_ref()
                            .map(|example| example.name.as_str()),
                    );
                    let init_sha = optional(
                        role.init_example
                            .as_ref()
                            .map(|example| example.expression_sha256.as_str()),
                    );
                    let config_type = optional(role.init_example.as_ref().and_then(|example| {
                        match &example.argument {
                            crate::evidence::state_roles::InitArgumentIdentity::Ground {
                                config_type,
                                ..
                            } => Some(config_type.as_str()),
                            crate::evidence::state_roles::InitArgumentIdentity::NoArgument => None,
                        }
                    }));
                    let config_sha = optional(role.init_example.as_ref().and_then(|example| {
                        match &example.argument {
                            crate::evidence::state_roles::InitArgumentIdentity::Ground {
                                config_sha256,
                                ..
                            } => Some(config_sha256.as_str()),
                            crate::evidence::state_roles::InitArgumentIdentity::NoArgument => None,
                        }
                    }));
                    let init_no_argument = matches!(
                        &role.init_argument,
                        Some(crate::evidence::state_roles::InitArgumentKind::NoArgument)
                    );
                    format!(
                        "({:?}, {:?}, {:?}, {:?}, {}, {}, {}, {}, {}, {}, {})",
                        role.op,
                        role.role.as_str(),
                        role.role_inv,
                        role.state_type,
                        closure_row,
                        closure_sha,
                        init,
                        init_sha,
                        config_sha,
                        config_type,
                        init_no_argument,
                    )
                })
                .collect();
        let _ = writeln!(
            adapters,
            "const STATE_ROLE_BINDINGS_SHA256: &str = {:?};\nconst STATE_ROLE_OPS: &[(&str, &str, &str, &str, Option<u64>, Option<&str>, Option<&str>, Option<&str>, Option<&str>, Option<&str>, bool)] = &[{}];\n",
            state_role_plan.expect("role plan present").bindings_sha256,
            static_roles.join(", "),
        );
    }

    // Suite registration. The checked planner is the source of row identity,
    // call attribution, and telemetry ordering; this emitter only supplies the
    // executable closure for each already planned row.
    let registration_plan =
        build_evidence_registration_plan(file, checked, manifest, options, state_role_plan, 0)?;
    let mut registration_cursor = RegistrationPlanCursor::new(&registration_plan);
    let id = |kind: &str, rest: &str| format!("warrant/{module}/{kind}/{rest}");
    let mut suite = String::new();
    if mixed_monitors {
        suite.push_str(
            "pub fn build_suite(fault: Fault) -> Suite {\n    let mixed_filter_os = std::env::var_os(\"WARRANT_EVIDENCE_FILTER\");\n    let mixed_filter = mixed_filter_os.as_ref().and_then(|value| value.to_str().map(str::to_owned));\n    let mixed_allowed = fault == Fault::None\n        && std::env::var_os(\"WARRANT_EVIDENCE_FAULT\").is_none()\n        && mixed_filter_os.is_none()\n        && std::env::var_os(\"WARRANT_EVIDENCE_ATTACK\").is_none();\n    let mixed_ticket = mixed_run_start(mixed_allowed, mixed_filter);\n    let mut suite = Suite::new();\n",
        );
    } else {
        suite.push_str(
            "pub fn build_suite(fault: Fault) -> Suite {\n    let mut suite = Suite::new();\n",
        );
    }
    for ex in &examples {
        let planned = registration_cursor.take(RegistrationExpectation {
            kind: "example",
            id: &id("example", &ex.name),
            claim: "",
            op: &ex.op,
            target: None,
            fault: None,
            span: file.span,
        })?;
        let meta = if mixed_monitors {
            format!(
                "Meta::new({:?}, {:?}, {:?}, {:?}).with_operations({})",
                planned.id,
                planned.kind,
                planned.op,
                planned.claim,
                telemetry_ops_literal(&registration_plan, planned)?,
            )
        } else {
            format!(
                "Meta::new({:?}, {:?}, {:?}, {:?})",
                planned.id, planned.kind, planned.op, planned.claim,
            )
        };
        let _ = write!(
            suite,
            "    reg(&mut suite, {meta}, move || {{\n        (example_verdict(example_{}(fault)), Stats::default(), String::new())\n    }});\n",
            ex.name
        );
    }
    for c in &claims {
        if c.kind == ClaimKind::Lemma {
            let planned = registration_cursor.take(RegistrationExpectation {
                kind: "lemma",
                id: &id("lemma", &c.name),
                claim: &c.name,
                op: "",
                target: None,
                fault: None,
                span: file.span,
            })?;
            let _ = write!(
                suite,
                "    reg(&mut suite, Meta::new({:?}, {:?}, {:?}, {:?}), move || {{\n        let (v, s) = exh_{}(fault);\n        (v, s, String::new())\n    }});\n",
                planned.id,
                planned.kind,
                planned.op,
                planned.claim,
                c.ident,
            );
            continue;
        }
        let exhaustive = registration_cursor.take(RegistrationExpectation {
            kind: "exhaustive",
            id: &id("exhaustive", &c.name),
            claim: &c.name,
            op: &c.op,
            target: None,
            fault: None,
            span: file.span,
        })?;
        let property = registration_cursor.take(RegistrationExpectation {
            kind: "property",
            id: &id("property", &c.name),
            claim: &c.name,
            op: &c.op,
            target: None,
            fault: None,
            span: file.span,
        })?;
        let fuzz = registration_cursor.take(RegistrationExpectation {
            kind: "fuzz",
            id: &id("fuzz", &c.name),
            claim: &c.name,
            op: &c.op,
            target: None,
            fault: None,
            span: file.span,
        })?;
        let exhaustive_id = exhaustive.id.clone();
        let exhaustive_kind = exhaustive.kind;
        let exhaustive_op = exhaustive.op.clone();
        let exhaustive_claim = exhaustive.claim.clone();
        let property_id = property.id.clone();
        let property_kind = property.kind;
        let property_op = property.op.clone();
        let property_claim = property.claim.clone();
        let fuzz_id = fuzz.id.clone();
        let fuzz_kind = fuzz.kind;
        let fuzz_op = fuzz.op.clone();
        let fuzz_claim = fuzz.claim.clone();
        let exhaustive_operations = telemetry_ops_literal(&registration_plan, exhaustive)?;
        let property_operations = telemetry_ops_literal(&registration_plan, property)?;
        let fuzz_operations = telemetry_ops_literal(&registration_plan, fuzz)?;
        let meta = if mixed_monitors {
            format!(
                "Meta::new({exhaustive_id:?}, {exhaustive_kind:?}, {exhaustive_op:?}, {exhaustive_claim:?}).with_operations({exhaustive_operations})",
            )
        } else {
            format!(
                "Meta::new({exhaustive_id:?}, {exhaustive_kind:?}, {exhaustive_op:?}, {exhaustive_claim:?})",
            )
        };
        let property_meta = if mixed_monitors {
            format!(
                "Meta::new({property_id:?}, {property_kind:?}, {property_op:?}, {property_claim:?}).with_operations({property_operations})",
            )
        } else {
            format!(
                "Meta::new({property_id:?}, {property_kind:?}, {property_op:?}, {property_claim:?})",
            )
        };
        let fuzz_meta = if mixed_monitors {
            format!(
                "Meta::new({fuzz_id:?}, {fuzz_kind:?}, {fuzz_op:?}, {fuzz_claim:?}).with_operations({fuzz_operations})",
            )
        } else {
            format!("Meta::new({fuzz_id:?}, {fuzz_kind:?}, {fuzz_op:?}, {fuzz_claim:?})",)
        };
        let _ = write!(
            suite,
            "    reg(&mut suite, Meta {{ domain: {describe}, {demoted}..{meta} }}, move || {{\n        let (v, s) = exh_{n}(fault);\n        (v, s, String::new())\n    }});\n\
             \x20   reg(&mut suite, Meta {{ seed: seed_of(\"claim/{module}/{label}\").to_string(), ..{property_meta} }}, move || {{\n        let (v, s) = prop_{n}(fault);\n        (v, s, String::new())\n    }});\n\
             \x20   reg(&mut suite, Meta {{ seed: seed_of(\"fuzz/{module}/{label}\").to_string(), ..{fuzz_meta} }}, move || {{\n        let (v, s) = fuz_{n}(fault, FUZZ_ITERATIONS);\n        (v, s, String::new())\n    }});\n",
            n = c.ident,
            label = c.name,
            property_meta = property_meta,
            fuzz_meta = fuzz_meta,
            describe = if v1 {
                format!(
                    "describe(CLAIM_{}_TYS, CLAIM_{}_NAMES)",
                    c.ident.to_uppercase(),
                    c.ident.to_uppercase()
                )
            } else {
                format!("describe(CLAIM_{}_TYS)", c.ident.to_uppercase())
            },
            demoted = if v1 {
                format!(
                    "demoted: CLAIM_{}_DEMOTED.iter().map(|s| s.to_string()).collect(), ",
                    c.ident.to_uppercase()
                )
            } else {
                String::new()
            },
        );
    }
    for t in &tabs {
        let planned = registration_cursor.take(RegistrationExpectation {
            kind: "table",
            id: &id("table", &t.name),
            claim: &t.name,
            op: &t.op,
            target: None,
            fault: None,
            span: file.span,
        })?;
        let operations = telemetry_ops_literal(&registration_plan, planned)?;
        let meta = if mixed_monitors {
            format!(
                "Meta::new({:?}, {:?}, {:?}, {:?}).with_operations({operations})",
                planned.id, planned.kind, planned.op, planned.claim,
            )
        } else {
            format!(
                "Meta::new({:?}, {:?}, {:?}, {:?})",
                planned.id, planned.kind, planned.op, planned.claim,
            )
        };
        let _ = write!(
            suite,
            "    reg(&mut suite, {meta}, move || {{\n        let (v, _) = tab_{n}(fault);\n        (v, Stats::default(), String::new())\n    }});\n",
            n = t.name,
        );
    }
    // WX-F driver obligations (VER04k 3.5), one test per obligation.
    for op in &op_decls {
        let Some(record) = manifest
            .bindings
            .get(op.name)
            .and_then(|b| b.driver.as_ref())
        else {
            continue;
        };
        let binding = &manifest.bindings[op.name];
        let (fns, obs) =
            driver_gen::obligation_fns(op, &env, record, &binding.negative_controls, options)?;
        adapters.push_str(&fns);
        let _ = writeln!(
            suite,
            "    driver_note_obligations(\"{}\", &[{}]);",
            op.name,
            obs.iter()
                .map(|o| format!("\"{o}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        for ob in &obs {
            let planned = registration_cursor.take(RegistrationExpectation {
                kind: "driver",
                id: &id("driver", &format!("{}/{}", op.name, ob)),
                claim: "",
                op: op.name,
                target: None,
                fault: Some(ob),
                span: op.span,
            })?;
            let note = if *ob == "shape" {
                "\"signatures pinned at compile time\".into()"
            } else {
                "String::new()"
            };
            let _ = write!(
                suite,
                "    reg(&mut suite, Meta::new({:?}, {:?}, {:?}, {:?}), move || {{\n        let (v, s) = obl_{}_{}(fault);\n        (v, s, {})\n    }});\n",
                planned.id,
                planned.kind,
                planned.op,
                planned.claim,
                op.name,
                ob.replace('-', "_"),
                note,
            );
        }
    }
    // Negative controls, per (suite kind, op, fault).
    let mut neg_wrappers = String::new();
    for t in &tabs {
        let _ = write!(
            neg_wrappers,
            "fn neg_tab_{n}(fault: Fault) -> Verdict {{\n    tab_{n}(fault).0\n}}\n\n",
            n = t.name
        );
    }
    for ex in &examples {
        if ex.typed_origin {
            let _ = write!(
                neg_wrappers,
                "fn neg_ex_{n}(target_op: &'static str, fault: Fault) -> ::std::option::Option<bool> {{\n    let completed = ::std::cell::Cell::new(false);\n    match catch_unwind(AssertUnwindSafe(|| V::__warrant_d202_example_eval_{n}(fault, ::std::option::Option::Some(target_op), &completed))) {{\n        Ok(value) => match V::__warrant_d202_example_classify(value) {{\n            ::std::option::Option::Some(false) if completed.get() => ::std::option::Option::Some(false),\n            ::std::option::Option::Some(true) => ::std::option::Option::Some(true),\n            ::std::option::Option::Some(false) | ::std::option::Option::None => ::std::option::Option::None,\n        }},\n        Err(_) => ::std::option::Option::None,\n    }}\n}}\n\n",
                n = ex.name
            );
        } else {
            let _ = write!(
                neg_wrappers,
                "fn neg_ex_{n}(fault: Fault) -> Verdict {{\n    example_verdict(example_{n}(fault))\n}}\n\n",
                n = ex.name
            );
        }
    }
    for c in &claims {
        if c.kind == ClaimKind::Lemma {
            continue;
        }
        if has_typed_exhaustive {
            if c.typed_exhaustive {
                let _ = write!(
                    neg_wrappers,
                    "fn neg_exh_{n}(target_op: &'static str, fault: Fault) -> MemberDetection {{\n    exh_{n}_member(::std::option::Option::Some(target_op), fault).2\n}}\n\n",
                    n = c.ident
                );
                let _ = write!(
                    neg_wrappers,
                    "fn neg_prop_{n}(target_op: &'static str, fault: Fault) -> MemberDetection {{\n    prop_{n}_member(::std::option::Option::Some(target_op), fault).2\n}}\n\n\
                     fn neg_fuz_{n}(target_op: &'static str, fault: Fault) -> MemberDetection {{\n    fuz_{n}_member(::std::option::Option::Some(target_op), fault, NEGCTL_FUZZ_ITERATIONS).2\n}}\n\n",
                    n = c.ident
                );
            } else {
                let _ = write!(
                    neg_wrappers,
                    "fn neg_exh_{n}(_target_op: &'static str, fault: Fault) -> MemberDetection {{\n    legacy_member_detection(&exh_{n}(fault).0)\n}}\n\n",
                    n = c.ident
                );
                let _ = write!(
                    neg_wrappers,
                    "fn neg_prop_{n}(_target_op: &'static str, fault: Fault) -> MemberDetection {{\n    legacy_member_detection(&prop_{n}(fault).0)\n}}\n\n\
                     fn neg_fuz_{n}(_target_op: &'static str, fault: Fault) -> MemberDetection {{\n    legacy_member_detection_fuzz(&fuz_{n}(fault, NEGCTL_FUZZ_ITERATIONS))\n}}\n\n",
                    n = c.ident
                );
            }
        } else {
            let _ = write!(
                neg_wrappers,
                "fn neg_exh_{n}(fault: Fault) -> Verdict {{\n    exh_{n}(fault).0\n}}\n\n\
                 fn neg_prop_{n}(fault: Fault) -> Verdict {{\n    prop_{n}(fault).0\n}}\n\n\
                 fn neg_fuz_{n}(fault: Fault) -> (Verdict, Stats) {{\n    fuz_{n}(fault, NEGCTL_FUZZ_ITERATIONS)\n}}\n\n",
                n = c.ident
            );
        }
    }
    for op in shapes.keys() {
        for kind in ["example", "exhaustive", "property", "fuzz", "table"] {
            let members: Vec<String> = if kind == "table" {
                tabs.iter()
                    .filter(|t| t.ops.iter().any(|o| o == op))
                    .map(|t| format!("(\"{n}\", neg_tab_{n})", n = t.name))
                    .collect()
            } else if kind == "example" {
                examples
                    .iter()
                    .filter(|e| e.ops.iter().any(|o| o == op))
                    .map(|e| format!("(\"{n}\", neg_ex_{n})", n = e.name))
                    .collect()
            } else {
                let pre = match kind {
                    "exhaustive" => "neg_exh",
                    "property" => "neg_prop",
                    _ => "neg_fuz",
                };
                claims
                    .iter()
                    .filter(|c| c.kind == ClaimKind::Subject && c.ops.iter().any(|o| o == op))
                    .map(|c| format!("(\"{}\", {pre}_{})", c.name, c.ident))
                    .collect()
            };
            if members.is_empty() {
                continue;
            }
            let run_result_type = if kind == "example" && has_typed_example {
                "::std::option::Option<bool>"
            } else if kind == "fuzz" {
                if has_typed_exhaustive {
                    "MemberDetection"
                } else {
                    "(Verdict, Stats)"
                }
            } else if has_typed_exhaustive && ["exhaustive", "property"].contains(&kind) {
                "MemberDetection"
            } else {
                "Verdict"
            };
            let member_function_type = if kind == "example" && has_typed_example {
                "fn(&'static str, Fault) -> ::std::option::Option<bool>".to_string()
            } else if has_typed_exhaustive
                && ["exhaustive", "property", "fuzz"].contains(&kind)
            {
                "fn(&'static str, Fault) -> MemberDetection".to_string()
            } else {
                format!("fn(Fault) -> {run_result_type}")
            };
            let detected_fn = if kind == "example" && has_typed_example {
                ""
            } else if has_typed_exhaustive && ["exhaustive", "property", "fuzz"].contains(&kind) {
                "is_detected_member"
            } else if kind == "fuzz" {
                "is_detected_fuzz"
            } else {
                "is_detected"
            };
            let scoped = shapes[op].scoped();
            for (fname, frust) in &op_faults[op] {
                let detected_call = if kind == "example" && has_typed_example {
                    format!(
                        "(|result: &::std::option::Option<bool>| *result == ::std::option::Option::Some(false))(&f(\"{op}\", {frust}))"
                    )
                } else if has_typed_exhaustive
                    && ["exhaustive", "property", "fuzz"].contains(&kind)
                {
                    format!("{detected_fn}(&f(\"{op}\", {frust}))")
                } else {
                    format!("{detected_fn}(&f({frust}))")
                };
                let planned = registration_cursor.take(RegistrationExpectation {
                    kind: "negctl",
                    id: &id("negctl", &format!("{kind}/{op}/{fname}")),
                    claim: "",
                    op,
                    target: Some(kind),
                    fault: Some(fname),
                    span: file.span,
                })?;
                if scoped {
                    // The fault attacks this operation only: another scalar
                    // adapter that lists the same fault must stay honest, or a
                    // fault applied consistently to every operation (the AES
                    // polynomial, say) would hide from every relational claim.
                    // The control stops at the first claim (document order)
                    // that catches the fault, so a 2^24-case claim that cannot
                    // catch it is not run to completion; `caught_by` names
                    // that first claim.
                    //
                    // WX-F: a needy driver fault additionally requires a drive
                    // of at least two elements to have executed (3.5): the
                    // static W0601 is fail-open on binder-dependent and
                    // model-shape drives, so only this runtime control closes
                    // semantically-small-but-syntactically-opaque vacuity.
                    let needy =
                        shapes[op] == Shape::Driver && NEEDY_FAULTS.iter().any(|n| n == fname);
                    if needy {
                        let _ = write!(
                            suite,
                            "    reg(&mut suite, Meta {{ fault: {fault:?}.into(), target: {target:?}.into(), ..Meta::new({idn:?}, {kind:?}, {op:?}, {claim:?}) }}, || {{\n\
                             \x20       let runs: [(&str, {member_function_type}); {len}] = [{members}];\n\
                             \x20       driver_take_max_driven(\"{op}\");\n\
                             \x20       let caught: Vec<&str> = attacking(\"{op}\", || runs.iter().find(|(_, f)| {detected_call}).map(|(n, _)| *n).into_iter().collect());\n\
                             \x20       negctl_result_driver(caught, \"{fname}\", driver_take_max_driven(\"{op}\"))\n    }});\n",
                            fault = planned.fault.as_deref().unwrap_or_default(),
                            target = planned.control_target.as_deref().unwrap_or_default(),
                            idn = planned.id,
                            kind = planned.kind,
                            op = planned.op,
                            claim = planned.claim,
                            len = members.len(),
                            members = members.join(", "),
                            member_function_type = member_function_type,
                            detected_call = detected_call,
                        );
                        continue;
                    }
                    let _ = write!(
                        suite,
                        "    reg(&mut suite, Meta {{ fault: {fault:?}.into(), target: {target:?}.into(), ..Meta::new({idn:?}, {row_kind:?}, {op:?}, {claim:?}) }}, || {{\n\
                         \x20       let runs: [(&str, {member_function_type}); {len}] = [{members}];\n\
                         \x20       let caught: Vec<&str> = attacking(\"{op}\", || runs.iter().find(|(_, f)| {detected_call}).map(|(n, _)| *n).into_iter().collect());\n\
                         \x20       negctl_result(caught, \"{fname}\")\n    }});\n",
                        fault = planned.fault.as_deref().unwrap_or_default(),
                        target = planned.control_target.as_deref().unwrap_or_default(),
                        idn = planned.id,
                        row_kind = planned.kind,
                        op = planned.op,
                        claim = planned.claim,
                        len = members.len(),
                        members = members.join(", "),
                        member_function_type = member_function_type,
                        detected_call = detected_call,
                    );
                    continue;
                }
                let _ = write!(
                    suite,
                    "    reg(&mut suite, Meta {{ fault: {fault:?}.into(), target: {target:?}.into(), ..Meta::new({idn:?}, {row_kind:?}, {op:?}, {claim:?}) }}, || {{\n\
                     \x20       let runs: [(&str, {member_function_type}); {len}] = [{members}];\n\
                     \x20       let caught: Vec<&str> = runs.iter().filter(|(_, f)| {detected_call}).map(|(n, _)| *n).collect();\n\
                     \x20       negctl_result(caught, \"{fname}\")\n    }});\n",
                    fault = planned.fault.as_deref().unwrap_or_default(),
                    target = planned.control_target.as_deref().unwrap_or_default(),
                    idn = planned.id,
                    row_kind = planned.kind,
                    op = planned.op,
                    claim = planned.claim,
                    len = members.len(),
                    members = members.join(", "),
                    member_function_type = member_function_type,
                    detected_call = detected_call,
                );
            }
        }
    }
    registration_cursor.finish(file.span)?;
    if mixed_monitors {
        suite.push_str("    mixed_run_finish(mixed_ticket);\n");
    }
    suite.push_str("    suite\n}\n");

    // WX-H: the `imin`/`imax` helpers are emitted only when some expression
    // uses them, so every other harness stays byte-identical.
    if body.contains("V::imin(") || body.contains("V::imax(") {
        features.insert("minmax");
    }
    if body.contains("V::concat(") {
        features.insert("concat");
    }
    // WX-D1 split built-ins: emitted only when some expression uses them, so
    // every other harness stays byte-identical.
    if body.contains("V::seq_take(")
        || body.contains("V::seq_drop(")
        || body.contains("V::seq_slice(")
    {
        features.insert("seqsplit");
    }
    // WX-D1 sequence builders, gated the same way.  Admission functions live in
    // `adapters`, so both are searched.
    if builds_sequences
        || [&body, &adapters]
            .iter()
            .any(|code| code.contains("V::seq_replicate(") || code.contains("V::seq_to_bytes("))
    {
        // The builders use `V::List`, which only the composite prelude
        // declares, and every node of their document is metered.  Whether a
        // document builds is read off the emitted code, so no kind of
        // expression site can be missed; it is then generated once more.
        if !builds_sequences {
            return generate_evidence_harness_with_tables_checked(
                file,
                manifest,
                options,
                table_set,
                checked,
                state_role_plan,
                true,
            );
        }
        features.insert("seqbuild");
        // The meter sizes `take`, `drop`, `slice` and `concat` with these.
        features.insert("seqsplit");
    }
    // WX-F lengths hints: the region ships only when some binder uses it.
    if body.contains("Ty::BytesHinted(") {
        features.insert("lengths");
    }
    // WX-F re-chunking: the region ships only when some binder is marked.
    if body.contains("Ty::ListDriven") {
        features.insert("rechunk");
    }
    if body.contains("V::fixed_n(") {
        features.insert("fixedn");
    }
    if WXE_FAULTS.iter().any(|(n, _)| used_faults.contains(*n)) {
        features.insert("bytefaults");
    }
    // WX-SV2: `fault_field_flip` is emitted only for a binding that names it,
    // so no harness written before the fault existed changes by a byte.
    if used_faults.contains("field-flip") {
        features.insert("fieldflip");
        features.insert("fieldfliphelper");
    }
    if D021_FAULTS.iter().any(|fault| used_faults.contains(*fault)) {
        features.insert("tuplefaults");
        features.insert("d021attack");
        let pairs: Vec<String> = op_faults
            .iter()
            .flat_map(|(op, faults)| {
                faults
                    .iter()
                    .filter(|(fault, _)| D021_FAULTS.contains(&fault.as_str()))
                    .map(move |(fault, _)| format!("({op:?}, {fault:?})"))
            })
            .collect();
        let _ = writeln!(
            adapters,
            "const HARNESS_D021_ATTACKS: &[(&str, &str)] = &[{}];\n",
            pairs.join(", ")
        );
        if used_faults.contains("tuple1-field-flip") {
            features.insert("fieldfliphelper");
        }
        if used_faults.contains("tuple1-field-flip-last") {
            features.insert("lastflip");
        }
    }
    // VOS-D101: `fault_bytes_field_flip` is emitted only for a binding that
    // names `bytes-field-flip`, so no harness written before the fault
    // existed changes by a byte.
    if used_faults.contains("bytes-field-flip") {
        features.insert("bytesfieldflip");
    }
    if used_faults.contains("field-flip")
        || used_faults.contains("bool-field-flip")
        || used_faults.contains("bytes-field-flip")
        || D021_FAULTS.iter().any(|fault| used_faults.contains(*fault))
    {
        // `fieldflip` is the shared, existing targeted-sabotage infrastructure.
        // Keep its rendered source unchanged for legacy adopters; the numeric
        // helper itself is separately gated above.
        features.insert("fieldflip");
        // The operations `WARRANT_EVIDENCE_ATTACK` may name (validated by `check_attack`).
        let names: Vec<String> = shapes.keys().map(|k| format!("{k:?}")).collect();
        let _ = write!(
            adapters,
            "const HARNESS_OPS: &[&str] = &[{}];\n\n",
            names.join(", ")
        );
    }
    if used_faults.contains("bool-field-flip") {
        features.insert("boolfieldflip");
        let names: Vec<String> = op_faults
            .iter()
            .filter(|(_, faults)| faults.iter().any(|(name, _)| name == "bool-field-flip"))
            .map(|(name, _)| format!("{name:?}"))
            .collect();
        let _ = write!(
            adapters,
            "const HARNESS_BOOL_FIELD_FLIP_OPS: &[&str] = &[{}];\n\n",
            names.join(", ")
        );
    }
    // VOS-039c: `fault_field_flip_last` is likewise emitted only for a binding
    // that names `field-flip-last`.  It has no `WARRANT_EVIDENCE_ATTACK`
    // semantics of its own: a flip of the last field cannot cancel against an
    // `init`/`alpha` pair the way a first-field flip can, because the oracle is
    // read by no abstraction.
    if used_faults.contains("field-flip-last") {
        features.insert("lastflip");
    }
    // WX-N: a v1 document with a fixed-width `Bytes<N>` anywhere labels that
    // domain `full` or `sample` instead of `set`.  Gated like the helpers above,
    // so no other harness changes by a byte (VER04j section 14.4).
    if v1 && body.contains("Ty::BytesN(") {
        features.insert("bytesn");
    }

    // Assemble.
    let mut out = String::new();
    let _ = write!(
        out,
        "// GENERATED BY coding_adventures_warrant_grammar::evidence (VER04h). DO NOT EDIT MANUALLY.\n\
         // Source: {spec}\n\
         // Source-SHA256: {sha}\n\
         // Target: Rust evidence harness (examples, bounded-exhaustive, property, fuzz, negative controls)\n\
         // Regenerate: cargo run -p coding_adventures_warrant_grammar --example gen_evidence\n\n\
         {allow_glob}use {krate}::*;\n\n\
         pub const MODULE: &str = \"{module}\";\n\
         pub const SPEC_PATH: &str = \"{spec}\";\n\
         pub const SPEC_SHA256: &str = \"{sha}\";\n\
         pub const EVIDENCE_SEED: u64 = {seed};\n\
         pub const PROPERTY_CASES: u64 = {pc};\n\
         pub const FUZZ_ITERATIONS: u64 = {fi};\n\
         pub const NEGCTL_FUZZ_ITERATIONS: u64 = {nfi};\n\
         pub const EXHAUSTIVE_BUDGET: u64 = {budget};\n\
         pub const DOMAIN_BYTES_BUDGET: u64 = {bbudget};\n\
         pub const MAX_FIXED_WIDTH: u64 = {maxw};\n\
         pub const VALUE_OVERHEAD: u64 = {vo};\n{obs_cap}\n",
        spec = options.spec_path,
        sha = options.spec_sha256,
        krate = options.package_crate,
        // An inout adapter calls its export by the fully qualified path (VER04k
        // section 4.6), so the glob import may be unused.
        allow_glob = if shapes.values().any(|s| *s == Shape::Inout) {
            "#[allow(unused_imports)]\n"
        } else {
            ""
        },
        seed = options.seed,
        pc = options.property_cases,
        fi = options.fuzz_iterations,
        nfi = options.negctl_fuzz_iterations,
        budget = options.exhaustive_budget,
        bbudget = DOMAIN_BYTES_BUDGET,
        maxw = MAX_FIXED_WIDTH,
        vo = VALUE_OVERHEAD,
        obs_cap = if obs || mixed_monitors {
            format!("pub const OBSERVER_CAP_BYTES: u64 = {OBSERVER_CAP_BYTES};\n")
        } else {
            String::new()
        },
    );
    out.push_str(&expand_prelude(&fault_block(&used_faults), &features));
    out.push_str("\n// ---------------------------------------------------------------------------\n// Generated from the Warrant document\n// ---------------------------------------------------------------------------\n\n");
    out.push_str(&body);
    out.push_str(&adapters);
    out.push_str(&neg_wrappers);
    out.push_str(&suite);
    Ok(out)
}

#[cfg(test)]
mod scope_tests {
    use super::{bool_field_flip_applies, bytes_field_flip_applies, scope_export_calls, Ty};

    fn record(fields: Vec<Ty>) -> Ty {
        Ty::Data {
            name: "Record".into(),
            ctors: vec![("Record".into(), fields)],
            record: true,
        }
    }

    #[test]
    fn prerequisite_scans_refuse_before_driver_expansion() {
        use super::prerequisite_scan_work;
        let bytes = 16_384;
        assert_eq!(
            prerequisite_scan_work(bytes, 127, (0, 0)).unwrap(),
            255 * bytes
        );
        assert!(prerequisite_scan_work(bytes, 128, (0, 0)).is_err());
        assert!(prerequisite_scan_work(usize::MAX, usize::MAX, (0, 0)).is_err());
    }

    #[test]
    fn bool_field_fault_shape_is_direct_record_with_at_most_one_wrapper() {
        let direct = record(vec![
            Ty::U8,
            Ty::Bool,
            Ty::Data {
                name: "Nested".into(),
                ctors: vec![("Nested".into(), vec![Ty::Bool])],
                record: true,
            },
        ]);
        assert!(bool_field_flip_applies(&direct));
        assert!(bool_field_flip_applies(&Ty::Res(
            Box::new(direct.clone()),
            vec!["ERR".into()],
            super::ErrName("E".into()),
        )));
        assert!(bool_field_flip_applies(&Ty::Opt(Box::new(direct))));

        let nested_only = record(vec![Ty::Data {
            name: "Nested".into(),
            ctors: vec![("Nested".into(), vec![Ty::Bool])],
            record: true,
        }]);
        assert!(!bool_field_flip_applies(&nested_only));
        assert!(!bool_field_flip_applies(&record(vec![Ty::U8])));
        assert!(!bool_field_flip_applies(&Ty::Data {
            name: "SingleVariant".into(),
            ctors: vec![("Only".into(), vec![Ty::Bool])],
            record: false,
        }));
        assert!(!bool_field_flip_applies(&Ty::Res(
            Box::new(Ty::Opt(Box::new(record(vec![Ty::Bool])))),
            vec!["ERR".into()],
            super::ErrName("E".into()),
        )));
        assert!(!bool_field_flip_applies(&Ty::Opt(Box::new(Ty::Res(
            Box::new(record(vec![Ty::Bool])),
            vec!["ERR".into()],
            super::ErrName("E".into()),
        )))));
        assert!(!bool_field_flip_applies(&Ty::Tuple(vec![Ty::Bool, Ty::U8])));
    }

    #[test]
    fn bytes_field_fault_shape_is_single_ctor_record_with_a_byte_field() {
        // `Cells(cells: Bytes<8>)`: the VOS-D101 shape.
        assert!(bytes_field_flip_applies(&record(vec![Ty::BytesN(8)])));
        assert!(bytes_field_flip_applies(&record(vec![Ty::Bytes])));
        // A byte field after numeric fields still counts: the fault takes
        // the first byte-string field, wherever it sits.
        assert!(bytes_field_flip_applies(&record(vec![Ty::Nat, Ty::Bytes])));
        // Numeric-only and flag-only records stay with their own faults.
        assert!(!bytes_field_flip_applies(&record(vec![Ty::Nat])));
        assert!(!bytes_field_flip_applies(&record(vec![Ty::Bool])));
        // Variants, tuples and nested-only records are refused.
        assert!(!bytes_field_flip_applies(&Ty::Data {
            name: "Variant".into(),
            ctors: vec![
                ("A".into(), vec![Ty::Bytes]),
                ("B".into(), vec![Ty::Bytes]),
            ],
            record: false,
        }));
        assert!(!bytes_field_flip_applies(&Ty::Tuple(vec![
            Ty::Bytes,
            Ty::Nat,
        ])));
        assert!(!bytes_field_flip_applies(&record(vec![Ty::Data {
            name: "Nested".into(),
            ctors: vec![("Nested".into(), vec![Ty::Bytes])],
            record: true,
        }])));
    }

    #[test]
    fn wraps_the_call_and_nothing_around_it() {
        let a = "fn op_f(a: u8) -> V {\n    let v: V = match f(p0, g(p1)) { Ok(r) => V::Bool(r) };\n}\n";
        let w = scope_export_calls(a, "f").unwrap();
        assert!(w.contains("match obs_call!(f(p0, g(p1))) {"), "{w}");
        // `op_f(` is the adapter's own name, not a call.
        assert!(w.starts_with("fn op_f("), "{w}");
    }

    #[test]
    fn a_path_prefix_belongs_to_the_wrapped_expression() {
        let w = scope_export_calls("x(pkg::sub::f(a))", "f").unwrap();
        assert_eq!(w, "x(obs_call!(pkg::sub::f(a)))");
    }

    #[test]
    fn every_call_is_wrapped_and_a_longer_identifier_is_not_a_call() {
        let a = "match fault { A => f(1), _ => f(2) } f_other(3) of(4)";
        let w = scope_export_calls(a, "f").unwrap();
        assert_eq!(
            w,
            "match fault { A => obs_call!(f(1)), _ => obs_call!(f(2)) } f_other(3) of(4)"
        );
    }

    #[test]
    fn a_call_nested_in_a_wrapped_call_is_wrapped_once() {
        let w = scope_export_calls("f(f(1))", "f").unwrap();
        assert_eq!(w, "obs_call!(f(f(1)))");
    }

    #[test]
    fn the_name_inside_a_string_literal_is_text_not_a_call() {
        let w =
            scope_export_calls("fault_for(\"f\", x); f(1); panic!(\"f(2) \\\" f\")", "f").unwrap();
        assert_eq!(
            w,
            "fault_for(\"f\", x); obs_call!(f(1)); panic!(\"f(2) \\\" f\")"
        );
    }

    #[test]
    fn no_call_and_an_unbalanced_call_are_refused() {
        assert!(scope_export_calls("fn op_f() {}", "f").is_none());
        assert!(scope_export_calls("let x = f;", "f").is_none());
        assert!(scope_export_calls("f(1, 2", "f").is_none());
    }

    #[test]
    fn one_unwrappable_occurrence_refuses_the_whole_adapter() {
        // The first call could be wrapped; the others are an unobserved export call.
        assert!(
            scope_export_calls("f(1); s.f(2)", "f").is_none(),
            "method call"
        );
        assert!(
            scope_export_calls("f(1); f::<u8>(2)", "f").is_none(),
            "turbofish"
        );
        assert!(
            scope_export_calls("f(1); let g = f;", "f").is_none(),
            "bare reference"
        );
        assert!(
            scope_export_calls("f(1); pkg::f::<u8>(2)", "f").is_none(),
            "path turbofish"
        );
    }
}

#[cfg(test)]
mod type_mentions_tests {
    use super::{ty_of_type, type_mentions, Ty, TyEnv};
    use crate::layout::{capture_layout, LayoutLimits};
    use crate::parser::{parse_document, Declaration, ParserLimits};
    use crate::source::{SourceDocument, SourceLimits};

    /// Does the generator's resolved `Ty` contain the record named `n`?
    fn ty_has(t: &Ty, n: &str) -> bool {
        match t {
            Ty::Data { name, ctors, .. } => {
                name == n || ctors.iter().any(|(_, fs)| fs.iter().any(|f| ty_has(f, n)))
            }
            Ty::Tuple(es) => es.iter().any(|e| ty_has(e, n)),
            Ty::Opt(i) | Ty::List(i) | Ty::Res(i, _, _) => ty_has(i, n),
            _ => false,
        }
    }

    const DOC: &str = "warrant t v1\n  record Impl(x: U8, c: U8)\n  record Other(x: U8)\n  error E = BAD\n  model State = Impl\n  model Deep = State\n  model Maybe = Option<State>\n  model Out = Result<Deep, E>\n  model Pair = (U8, Maybe)\n  model Count = U8\n  model Wide = List<Count>\n  record Holder(s: Maybe, n: U8)\n  model Cyc = Cyc\n  op f0(a: Impl, b: State, c: Deep, d: Maybe, e: Out, g: Pair, h: Holder) -> U8\n  op f1(a: Other, b: Count, c: Wide, d: Option<U8>, e: Bytes, g: (U8, Bool), h: Result<Count, E>) -> U8\n  op f2(a: Cyc, b: Nope) -> U8\n";

    /// Every parameter type of `f0` and `f1`: the gate's answer is the generator's.
    #[test]
    fn agrees_with_the_generators_own_resolution_on_every_alias_shape() {
        let doc = SourceDocument::admit(DOC.as_bytes(), SourceLimits::default()).unwrap();
        let toks = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&toks, &doc, ParserLimits::default()).unwrap();
        let env = TyEnv::new(&file);
        let mut n = 0;
        for d in &file.declarations {
            let Declaration::Op(o) = d else { continue };
            if o.name == "f2" {
                continue;
            }
            for p in &o.params {
                let generated = ty_of_type(&p.param_type, &env, true, p.span, 0).expect("resolves");
                assert_eq!(
                    type_mentions(&file, &p.param_type, "Impl"),
                    ty_has(&generated, "Impl"),
                    "{}.{}",
                    o.name,
                    p.name
                );
                n += 1;
            }
        }
        assert_eq!(n, 14);
    }

    /// What the generator cannot resolve is a mention: an alias cycle, an unknown name.
    #[test]
    fn what_it_cannot_resolve_counts_as_a_mention() {
        let doc = SourceDocument::admit(DOC.as_bytes(), SourceLimits::default()).unwrap();
        let toks = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&toks, &doc, ParserLimits::default()).unwrap();
        for d in &file.declarations {
            let Declaration::Op(o) = d else { continue };
            if o.name == "f2" {
                for p in &o.params {
                    assert!(type_mentions(&file, &p.param_type, "Impl"), "{}", p.name);
                }
            }
        }
    }
}

#[cfg(test)]
mod d021a_type_tests {
    use super::{drop_state_update_applies, predecessor_values, record_change, Ty};
    use crate::checker::{CheckedOp, Type};
    fn op(arg: Type, state: Type) -> CheckedOp {
        CheckedOp {
            name: "step".into(),
            static_params: vec![],
            params: vec![("s".into(), arg)],
            return_type: Type::Tuple(vec![Type::Bool, state]),
            is_fresh: false,
            span: (0, 0),
        }
    }
    #[test]
    fn drop_state_update_uses_exact_resolved_type_identity() {
        let state = Type::Adt("Cell".into());
        assert!(drop_state_update_applies(Some(&op(
            state.clone(),
            state.clone()
        ))));
        assert!(!drop_state_update_applies(Some(&op(
            Type::Adt("Other".into()),
            Type::Adt("Cell".into())
        ))));
        assert!(drop_state_update_applies(Some(&op(Type::U8, Type::U8))));
        assert!(!drop_state_update_applies(Some(&op(Type::Nat, Type::U8))));
        assert!(drop_state_update_applies(Some(&op(
            Type::Result(Box::new(Type::Bool), "Failure".into()),
            Type::Result(Box::new(Type::Bool), "Failure".into())
        ))));
        assert!(!drop_state_update_applies(Some(&op(
            Type::Result(Box::new(Type::Bool), "FailureA".into()),
            Type::Result(Box::new(Type::Bool), "FailureB".into())
        ))));
    }

    #[test]
    fn a_single_constructor_variant_is_not_a_record_fault_target() {
        let only = Ty::Data {
            name: "Only".into(),
            ctors: vec![("Only".into(), vec![Ty::Bool])],
            record: false,
        };
        assert!(predecessor_values(&only).is_none());
        assert!(record_change(&only).is_none());
    }
}
