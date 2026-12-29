//! # The `machine` and `refines` checker (VER04y slice 3)
//!
//! This module is the checker half of `profile machine`.  The parser (slice 2) reads
//! the shape of a `machine` block and of a `refines` block; this module decides what
//! the shape *means*.  It does **three** jobs and evaluates **nothing**:
//!
//! ```text
//!   1. flat-able types   which records and tuples are hardware values   (VER04y 3.2)
//!   2. machine rows      state / inputs / init / step / inv / out        (VER04y 4.3)
//!   3. refines rows      impl / spec / abs / steps / ... and `abs`       (VER04y 5.3, 5.4)
//! ```
//!
//! "Evaluates nothing" is a design rule, not a coincidence.  The checker reads the
//! *types* of the models a machine names (the model pass has already typed every body)
//! and the *syntax* of `abs`.  It never runs a model, so a machine whose `step` would
//! loop for ever, divide by zero or overflow a counter still checks: whether `step` is
//! the *right* transition is what a `refines` claim is for, and that claim is discharged
//! by a SAT proof in a later slice, not by this pass.
//!
//! ## 1. Flat-able types (FT)
//!
//! A machine's state, input and output are records and tuples of `Bool` and `Bits<N>`:
//!
//! ```text
//!   FT ::= Bool | Bits<N>
//!        | record R(f1: FT, ..., fn: FT)        1 <= n <= 32
//!        | (FT, ..., FT)                        2 <= arity <= 8
//!
//!   depth(Bool) = depth(Bits<N>) = 0           depth(aggregate) = 1 + max depth(field)
//!   an FT has depth <= 4, a canonical leaf path <= 256 bytes, and at most
//!   `max_state_bits` (state) or `max_io_bits` (input, output) leaf bits.
//! ```
//!
//! Types form a shared DAG: a record of 32 fields each of a record of 32 fields (four
//! levels) names `32^4` leaves while being a handful of lines of source.  So the leaf
//! count is a **memoised per-type sum** ([`FtInfo`], one entry per named record), taken
//! before any layout is built, with an early exit as soon as the running sum passes
//! the largest ceiling.  The recursion itself is cut at nesting level 4, so a chain of
//! a thousand nested records is refused after five steps, not after a thousand.
//!
//! ## 2. The flat layout
//!
//! The layout of a flat-able value is its leaves, **in declaration order, depth first**,
//! the first field in the lowest flat bits (VER04y 3.6):
//!
//! ```text
//!   record Acc(acc: Bits<4>, cy: Bool)
//!
//!   leaf 0   path "acc"   width 4   flat bits 0..3
//!   leaf 1   path "cy"    width 1   flat bit  4
//!
//!   a nested record is its leaves in place:   Pair(lo: Acc, hi: Acc)
//!   "lo.acc" 0..3   "lo.cy" 4   "hi.acc" 5..8   "hi.cy" 9
//!   a tuple is its components, named by index: (Bits<4>, Bool)  ->  "0" 0..3, "1" 4
//! ```
//!
//! A bare `Bits<12>` or `Bool` state is one leaf whose path is the empty string.
//!
//! ## 3. `abs` is wiring
//!
//! `abs` maps an implementation state to a specification state and may do nothing but
//! move bits.  The checker therefore evaluates it **abstractly**: every value is a list
//! of *source bits* (the flat index of the implementation bit each result bit comes
//! from) and the only forms that exist are the ones that move bits.
//!
//! ```text
//!   s                    the whole implementation state: bit i comes from impl bit i
//!   s.f   s.0            projection: the sources of that field or component
//!   extract<hi,lo>(w)    the sources at positions lo..=hi of w
//!   concat(a, b)         b's sources (low) then a's sources (high)
//!   bit(w, i)            the one source at position i  (i >= width: refused)
//!   R(w1, ..., wn)       a record: its fields' wires, in order
//!   (w1, ..., wn)        a tuple
//! ```
//!
//! Anything else (a literal, `+`, `if`, a model call, `set`) has no source and is
//! W0816.  What is left is a map from each spec bit to the impl bit that feeds it, and
//! three rules read it (a worked example is in the `abs` tests):
//!
//! ```text
//!   impl bits:   pc[0..11]  acc[12..15]  cy[16]   phase[17]  ir[18..25]
//!                  |           |           |        control     control
//!   abs bits:    pc          acc         cy        (not read)  (not read)
//!
//!   coverage      every spec bit has exactly one source, and no impl bit feeds two
//!   completeness  every impl leaf is wholly read by abs, or is named in `control`
//!   granularity   a leaf is read wholly or not at all; a half-read leaf is refused
//! ```

use std::collections::{BTreeMap, HashMap};

use super::*;

// ── The limits of VER04y section 9 ──────────────────────────────────────────

/// Deepest nesting of records and tuples (VER04y 3.2): `Bool` and `Bits<N>` are depth
/// 0, an aggregate is `1 + max` of its fields.  Depth 5 is W0817.
pub const MAX_FT_DEPTH: usize = 4;

/// Longest canonical leaf path, and longest `f<index>_<path>` identifier built from
/// one, in bytes (VER04y 3.6).  Over it is W0817.
pub const MAX_PATH_BYTES: usize = 256;

/// Most `machine` declarations in a document (VER04y 4.3).  Over it is W0602.
pub const MAX_MACHINES: usize = 64;

/// Most `refines` claims in a document (VER04y 9).  Over it is W0602.
pub const MAX_REFINES_CLAIMS: usize = 256;

/// Leaf bits of a state type: default and ceiling (VER04y 9; the ceiling is
/// `hw_proof::MAX_STATE_BITS`).
pub const DEFAULT_STATE_BITS: u32 = 256;
pub const STATE_BITS_CEILING: u32 = 1024;
/// Leaf bits of an input or output type: default and ceiling (VER04y 9).
pub const DEFAULT_IO_BITS: u32 = 64;
pub const IO_BITS_CEILING: u32 = 128;
/// Largest `steps K`: default and ceiling (VER04y 9; the ceiling is
/// `hw_proof::MAX_REFINE_K`).
pub const DEFAULT_STEPS: u32 = 4;
pub const STEPS_CEILING: u32 = 8;

/// How far the abstract evaluation of `abs` may recurse.  A parsed body is never this
/// deep (the parser bounds it); a hand-built AST has no parser behind it.
const MAX_WIRE_DEPTH: usize = 256;

/// The three limits of VER04y section 9 that the checker enforces, each with a default
/// and a hard ceiling.  A limit may be raised up to its ceiling and no further; a value
/// of 0 or above the ceiling is refused by [`MachineLimits::validate`] (W0602) before
/// anything else is read.
///
/// ```text
///                          default   ceiling
///   max_state_bits           256      1024     leaf bits of a state type
///   max_io_bits               64       128     leaf bits of an input or output type
///   max_steps                  4         8     the largest `steps K`
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineLimits {
    pub max_state_bits: u32,
    pub max_io_bits: u32,
    pub max_steps: u32,
}

impl Default for MachineLimits {
    fn default() -> Self {
        Self {
            max_state_bits: DEFAULT_STATE_BITS,
            max_io_bits: DEFAULT_IO_BITS,
            max_steps: DEFAULT_STEPS,
        }
    }
}

impl MachineLimits {
    /// The ceilings: every limit at its largest permitted value.
    pub fn ceilings() -> Self {
        Self {
            max_state_bits: STATE_BITS_CEILING,
            max_io_bits: IO_BITS_CEILING,
            max_steps: STEPS_CEILING,
        }
    }

    /// W0602 if any limit is 0 or above its ceiling.
    pub fn validate(&self) -> Result<(), CheckerError> {
        let check = |name: &str, value: u32, ceiling: u32| {
            if value == 0 || value > ceiling {
                Err(CheckerError {
                    code: DiagnosticCode::W0602,
                    kind: CheckerErrorKind::MachineRule(format!(
                        "machine limit `{name}` is {value}, outside 1..={ceiling}"
                    )),
                    span: (0, 0),
                })
            } else {
                Ok(())
            }
        };
        check("max_state_bits", self.max_state_bits, STATE_BITS_CEILING)?;
        check("max_io_bits", self.max_io_bits, IO_BITS_CEILING)?;
        check("max_steps", self.max_steps, STEPS_CEILING)
    }
}

// ── What the checker hands on ───────────────────────────────────────────────

/// One leaf of a flat-able value: where a `Bool` or `Bits<N>` sits in the flat vector
/// (VER04y 3.6).  `offset` is the flat index of the leaf's bit 0 (its LSB).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatLeaf {
    /// The canonical leaf path: field names and tuple indices joined by `.`, no
    /// parameter prefix; the empty string when the whole type is one leaf.
    pub path: String,
    pub width: u32,
    pub offset: u32,
}

/// A checked `machine` (VER04y 4): the resolved types, the names of the models its
/// rows name, and the flat layout of each type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedMachine {
    pub name: String,
    pub state: Type,
    pub inputs: Type,
    /// The output type, when the machine has an `out` row.
    pub out: Option<Type>,
    pub init: String,
    pub step: String,
    pub inv: Option<String>,
    pub out_model: Option<String>,
    pub state_layout: Vec<FlatLeaf>,
    pub input_layout: Vec<FlatLeaf>,
    pub out_layout: Vec<FlatLeaf>,
    /// Every record the state and the inputs type mention, by name, with its fields
    /// in declaration order and their resolved types: what the evaluator needs to
    /// tell whether a value handed to `run_machine` really is a `state` or `inputs`.
    pub records: BTreeMap<String, Vec<(String, Type)>>,
    pub span: (usize, usize),
}

/// A checked `refines` claim (VER04y 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedRefines {
    pub name: String,
    pub impl_machine: String,
    pub spec_machine: String,
    pub abs: String,
    pub steps: u32,
    /// The `inv` row as written.  `None` means *absent*, which VER04y 5.4 reads as "the
    /// implementation machine's own `inv`" (and `True` if it has none); this field does not
    /// say which, and the same holds for the `ext`/`done` defaults of a one-step claim.
    /// Slice 6 (discharge) must materialise these defaults; the checker does not.
    pub inv: Option<String>,
    pub boundary: Option<String>,
    /// The canonical leaf paths of the implementation state that `abs` does not read.
    pub control: Vec<String>,
    pub ext: BTreeMap<u32, String>,
    pub done: BTreeMap<u32, String>,
    pub obs: BTreeMap<u32, String>,
    /// For each flat bit of the specification state, the flat bit of the
    /// implementation state that feeds it: the wiring of `abs`, read off its syntax.
    pub abs_map: Vec<u32>,
    pub span: (usize, usize),
}

/// The checked machines and claims of a document, each by name.
pub(super) type CheckedMachineSet = (
    BTreeMap<String, CheckedMachine>,
    BTreeMap<String, CheckedRefines>,
);

/// The measure of a flat-able type: nesting depth, leaf bits and the length of its
/// longest canonical leaf path.  Memoised per named record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FtInfo {
    depth: usize,
    bits: u64,
    path: usize,
}

/// The value of an abstract evaluation of `abs` (module doc, section 3): a list of
/// source bits, or an aggregate of values keyed by field name / tuple index.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wire {
    Leaf(Vec<u32>),
    Agg(Vec<(String, Wire)>),
}

impl Wire {
    fn size(&self) -> usize {
        match self {
            Wire::Leaf(v) => v.len(),
            Wire::Agg(fs) => fs.iter().map(|(_, w)| w.size()).sum(),
        }
    }

    fn flatten_into(&self, out: &mut Vec<u32>) {
        match self {
            Wire::Leaf(v) => out.extend_from_slice(v),
            Wire::Agg(fs) => fs.iter().for_each(|(_, w)| w.flatten_into(out)),
        }
    }
}

/// How many decimal digits `n` has.
fn digits(n: usize) -> usize {
    n.to_string().len()
}

fn rule(code: DiagnosticCode, msg: impl Into<String>, span: (usize, usize)) -> CheckerError {
    CheckerError {
        code,
        kind: CheckerErrorKind::MachineRule(msg.into()),
        span,
    }
}

fn w0815(msg: impl Into<String>, span: (usize, usize)) -> CheckerError {
    rule(DiagnosticCode::W0815, msg, span)
}

fn w0816(msg: impl Into<String>, span: (usize, usize)) -> CheckerError {
    rule(DiagnosticCode::W0816, msg, span)
}

fn w0817(msg: impl Into<String>, span: (usize, usize)) -> CheckerError {
    rule(DiagnosticCode::W0817, msg, span)
}

/// Record a row in its slot, or refuse a second one.
fn once<T>(
    slot: &mut Option<T>,
    value: T,
    word: &str,
    code: DiagnosticCode,
    span: (usize, usize),
) -> Result<(), CheckerError> {
    if slot.is_some() {
        return Err(rule(code, format!("row `{word}` is given twice"), span));
    }
    *slot = Some(value);
    Ok(())
}

impl<'a> Checker<'a> {
    // ── 1. flat-able types ──────────────────────────────────────────────────

    /// Charge `n` units of work (a clone of `n` source bits costs `n`).
    fn charge_work_n(&mut self, n: usize, span: (usize, usize)) -> Result<(), CheckerError> {
        self.work_count = self.work_count.saturating_add(n.max(1));
        if self.work_count > self.limits.max_work {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::WorkBudgetExceeded,
                span,
            });
        }
        Ok(())
    }

    /// The measure of `ty`, or W0817 if it is not a hardware value.
    ///
    /// `level` is how deep in the type the walk already is.  An aggregate at level 4
    /// would make the root depth 5, so it is refused at once: the recursion never
    /// goes more than five levels, whatever the type's shape.
    fn ft_info(
        &mut self,
        ty: &Type,
        level: usize,
        span: (usize, usize),
    ) -> Result<FtInfo, CheckerError> {
        self.charge_work_n(1, span)?;
        let leaf = FtInfo {
            depth: 0,
            bits: 0,
            path: 0,
        };
        match ty {
            Type::Bool => Ok(FtInfo { bits: 1, ..leaf }),
            Type::Bits(n) => Ok(FtInfo {
                bits: u64::from(*n),
                ..leaf
            }),
            Type::Tuple(ts) => {
                let keys: Vec<String> = (0..ts.len()).map(|i| i.to_string()).collect();
                self.aggregate_info(
                    ts.iter().zip(keys.iter().map(String::as_str)),
                    ts.len(),
                    2..=8,
                    level,
                    span,
                )
            }
            Type::Adt(name) => {
                // The memo is keyed by the record's name only, and a record can be
                // reached at more than one level (two fields of one type, or two
                // machines sharing a record).  Its measure does not depend on the
                // level, but whether it fits does: a record of depth `d` reached at
                // `level` makes the root `level + d` deep.  The cold walk below refuses
                // that through `aggregate_info`'s entry guard; a memo hit must refuse
                // it here, or a record first measured shallow would be accepted deep
                // and its lowest leaves dropped from the flat layout.
                if let Some(info) = self.ft_memo.get(name).copied() {
                    if level + info.depth > MAX_FT_DEPTH {
                        return Err(w0817(
                            format!(
                                "nesting deeper than {MAX_FT_DEPTH} levels is not a hardware value"
                            ),
                            span,
                        ));
                    }
                    return Ok(info);
                }
                let Some(adt) = self.adts.get(name).filter(|a| a.is_record) else {
                    return Err(w0817(
                        format!("`{name}` is a variant, not a hardware value"),
                        span,
                    ));
                };
                let fields: Vec<(String, Type)> = adt.ctors[0].fields.clone();
                let info = self.aggregate_info(
                    fields.iter().map(|(n, t)| (t, n.as_str())),
                    fields.len(),
                    1..=32,
                    level,
                    span,
                )?;
                self.ft_memo.insert(name.clone(), info);
                Ok(info)
            }
            other => Err(w0817(
                format!(
                    "`{}` is not a hardware value (only Bool, Bits<N> and records and tuples of them are)",
                    other.display_name()
                ),
                span,
            )),
        }
    }

    /// The measure of an aggregate from its `(field type, key)` pairs.
    fn aggregate_info<'t>(
        &mut self,
        fields: impl Iterator<Item = (&'t Type, &'t str)>,
        count: usize,
        arity: std::ops::RangeInclusive<usize>,
        level: usize,
        span: (usize, usize),
    ) -> Result<FtInfo, CheckerError> {
        // The parser already holds records to 1..=32 fields and tuples to 2..=8
        // components (VER04y 3.2); the checker's AST is public, so a hand-built
        // aggregate outside the range is refused here and not trusted.
        if !arity.contains(&count) {
            return Err(w0817(
                format!(
                    "an aggregate of {count} components is not a hardware value ({}..={} are)",
                    arity.start(),
                    arity.end()
                ),
                span,
            ));
        }
        if level >= MAX_FT_DEPTH {
            return Err(w0817(
                format!("nesting deeper than {MAX_FT_DEPTH} levels is not a hardware value"),
                span,
            ));
        }
        let (mut depth, mut bits, mut path) = (0usize, 0u64, 0usize);
        for (t, key) in fields {
            let c = self.ft_info(t, level + 1, span)?;
            depth = depth.max(c.depth);
            bits = bits.saturating_add(c.bits);
            // A child that is itself a leaf adds only its key; an aggregate adds its
            // key, a dot and its own longest path.
            let child_leaf = matches!(t, Type::Bool | Type::Bits(_));
            let p = if child_leaf {
                key.len()
            } else {
                key.len().saturating_add(1).saturating_add(c.path)
            };
            path = path.max(p);
            // Early exit: no limit accepts more than the largest ceiling.
            if bits > u64::from(STATE_BITS_CEILING) {
                return Err(w0817(
                    format!("more than {STATE_BITS_CEILING} leaf bits is not a hardware value"),
                    span,
                ));
            }
        }
        // `level + depth + 1 <= MAX_FT_DEPTH` holds here: the entry guard refused
        // `level >= MAX_FT_DEPTH` on a cold walk, and a memo hit in `ft_info` refuses
        // `level + depth > MAX_FT_DEPTH` for a child reached at `level + 1`.
        Ok(FtInfo {
            depth: depth + 1,
            bits,
            path,
        })
    }

    /// W0817 unless `ty` is a hardware value of at most `limit` leaf bits whose
    /// canonical paths fit [`MAX_PATH_BYTES`].  `what` names the position in the
    /// message.
    fn ft_check(
        &mut self,
        ty: &Type,
        limit: u32,
        what: &str,
        span: (usize, usize),
    ) -> Result<FtInfo, CheckerError> {
        // A W0817 from the walk says what is wrong with the type; say where it is.
        let info = self.ft_info(ty, 0, span).map_err(|mut e| {
            if let (DiagnosticCode::W0817, CheckerErrorKind::MachineRule(m)) = (e.code, &mut e.kind)
            {
                *m = format!("{what}: {m}");
            }
            e
        })?;
        // Belt and braces for the guards in `ft_info` / `aggregate_info`: a hardware
        // value is never more than `MAX_FT_DEPTH` aggregates deep.
        if info.depth > MAX_FT_DEPTH {
            return Err(w0817(
                format!(
                    "{what}: nesting deeper than {MAX_FT_DEPTH} levels is not a hardware value"
                ),
                span,
            ));
        }
        if info.path > MAX_PATH_BYTES {
            return Err(w0817(
                format!(
                    "{what}: a canonical leaf path of {} bytes is over {MAX_PATH_BYTES}",
                    info.path
                ),
                span,
            ));
        }
        if info.bits > u64::from(limit) {
            return Err(w0817(
                format!(
                    "{what}: {} leaf bits is over the limit of {limit}",
                    info.bits
                ),
                span,
            ));
        }
        Ok(info)
    }

    /// The flat layout of an already-checked hardware value.  Also refuses (W0817) an
    /// `f<index>_<path>` identifier over [`MAX_PATH_BYTES`], which the netlist adapter
    /// will build from each leaf (VER04y 3.6).
    fn layout_of(&self, ty: &Type, span: (usize, usize)) -> Result<Vec<FlatLeaf>, CheckerError> {
        let mut out = Vec::new();
        let mut offset = 0u32;
        // `flatten_into` says whether it reached every leaf.  After `ft_check` it
        // always does; if it ever did not, a layout missing leaves would let the
        // completeness rule of `refines` be checked against a truncated state, so it
        // is refused rather than returned.
        if !self.flatten_into(ty, "", 0, &mut offset, &mut out) {
            return Err(w0817(
                format!("nesting deeper than {MAX_FT_DEPTH} levels is not a hardware value"),
                span,
            ));
        }
        for (i, leaf) in out.iter().enumerate() {
            if 2 + digits(i) + leaf.path.len() > MAX_PATH_BYTES {
                return Err(w0817(
                    format!(
                        "the identifier for leaf `{}` is over {MAX_PATH_BYTES} bytes",
                        leaf.path
                    ),
                    span,
                ));
            }
        }
        Ok(out)
    }

    /// The records `ty` mentions, transitively.  Each is visited once (the map is the
    /// visited set), and `ty` has passed `ft_check`, so the walk is at most
    /// [`MAX_FT_DEPTH`] levels deep.
    fn collect_records(&self, ty: &Type, out: &mut BTreeMap<String, Vec<(String, Type)>>) {
        match ty {
            Type::Tuple(items) => items.iter().for_each(|t| self.collect_records(t, out)),
            Type::Adt(name) if !out.contains_key(name) => {
                if let Some(ctor) = self.adts.get(name).and_then(|a| a.ctors.first()) {
                    out.insert(name.clone(), ctor.fields.clone());
                    for (_, field) in &ctor.fields {
                        self.collect_records(field, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn flatten_into(
        &self,
        ty: &Type,
        path: &str,
        level: usize,
        offset: &mut u32,
        out: &mut Vec<FlatLeaf>,
    ) -> bool {
        let join = |key: &str| {
            if path.is_empty() {
                key.to_string()
            } else {
                format!("{path}.{key}")
            }
        };
        let mut push = |width: u32, offset: &mut u32| {
            out.push(FlatLeaf {
                path: path.to_string(),
                width,
                offset: *offset,
            });
            *offset += width;
        };
        // The type has been through `ft_check`, so the level never passes 4 and the
        // total width never passes 1024.  The guard keeps the function total, and the
        // `false` it returns makes `layout_of` refuse instead of truncating.
        if level > MAX_FT_DEPTH {
            return false;
        }
        match ty {
            Type::Bool => {
                push(1, offset);
                true
            }
            Type::Bits(n) => {
                push(*n, offset);
                true
            }
            Type::Tuple(ts) => ts
                .iter()
                .enumerate()
                .all(|(i, t)| self.flatten_into(t, &join(&i.to_string()), level + 1, offset, out)),
            Type::Adt(name) => match self.adts.get(name).filter(|a| a.is_record) {
                Some(adt) => adt.ctors[0]
                    .fields
                    .iter()
                    .all(|(f, t)| self.flatten_into(t, &join(f), level + 1, offset, out)),
                None => false,
            },
            _ => false,
        }
    }

    // ── Names of the rows ───────────────────────────────────────────────────

    /// Is `name` something other than a model: a type, constructor, operation,
    /// machine or built-in?  Used to tell "wrong kind" (the row's own code) from
    /// "unknown" (W0202).
    fn is_non_model_name(&self, name: &str) -> bool {
        self.type_aliases.contains_key(name)
            || self.adt_raw.contains_key(name)
            || self.errors.contains_key(name)
            || self.ctor_index.contains_key(name)
            || self.operations.contains_key(name)
            || self.machine_names.contains(name)
            || self.test_symbols.contains(name)
            || V0_BUILTINS.contains(&name)
            || (self.file.version == Version::V1
                && (V1_TYPES.contains(&name) || V1_FUNCTIONS.contains(&name)))
    }

    /// The model a row names.  An unknown name is W0202; a name of the wrong kind is
    /// `code`.
    fn machine_model_row(
        &self,
        name: &str,
        code: DiagnosticCode,
        span: (usize, usize),
    ) -> Result<&'a ModelDecl<'a>, CheckerError> {
        if let Some(m) = self.models.get(name) {
            return Ok(m);
        }
        if self.is_non_model_name(name) {
            return Err(rule(code, format!("`{name}` is not a model"), span));
        }
        Err(CheckerError {
            code: DiagnosticCode::W0202,
            kind: CheckerErrorKind::UnboundName(name.to_string()),
            span,
        })
    }

    /// The type a `state` or `inputs` row names.
    fn machine_type_row(
        &mut self,
        name: &'a str,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        // An example or claim may share a name with a type (the test-name namespace is
        // separate), so a name that is a type is never refused as "not a type".
        let is_type = self.adt_raw.contains_key(name) || self.type_aliases.contains_key(name);
        if !is_type
            && (self.models.contains_key(name)
                || self.operations.contains_key(name)
                || self.machine_names.contains(name)
                || self.test_symbols.contains(name)
                || self.ctor_index.contains_key(name))
        {
            return Err(w0815(format!("`{name}` is not a type"), span));
        }
        self.resolve_type(&TypeExpr::Named { name, span }, &[])
    }

    /// The signature rule of a model a machine or claim names (VER04y 4.3, 5.4).
    ///
    /// Order: first every parameter and the result must be a hardware value (W0817),
    /// then the shape must be exactly `params -> result` (`code`).  `result` of `None`
    /// means "any hardware value of at most `max_io_bits`" (the `out` row).
    #[allow(clippy::too_many_arguments)]
    fn machine_signature(
        &mut self,
        cm: &CheckedModel,
        what: &str,
        params: &[&Type],
        result: Option<&Type>,
        code: DiagnosticCode,
    ) -> Result<(), CheckerError> {
        let state_limit = self.machine_limits.max_state_bits;
        for (pname, pty) in &cm.params {
            self.ft_check(
                pty,
                state_limit,
                &format!("parameter `{pname}` of `{}`", cm.name),
                cm.span,
            )?;
        }
        let io_limit = self.machine_limits.max_io_bits;
        let result_limit = if result.is_none() {
            io_limit
        } else {
            state_limit
        };
        self.ft_check(
            &cm.target_type,
            result_limit,
            &format!("the result of `{}`", cm.name),
            cm.span,
        )?;
        if cm.params.len() != params.len() {
            return Err(rule(
                code,
                format!(
                    "{what} `{}` takes {} parameter{}, it needs {}",
                    cm.name,
                    cm.params.len(),
                    if cm.params.len() == 1 { "" } else { "s" },
                    params.len()
                ),
                cm.span,
            ));
        }
        for ((pname, pty), want) in cm.params.iter().zip(params) {
            if pty != *want {
                return Err(rule(
                    code,
                    format!(
                        "{what} `{}`: parameter `{pname}` has type {}, it needs {}",
                        cm.name,
                        pty.display_name(),
                        want.display_name()
                    ),
                    cm.span,
                ));
            }
        }
        if let Some(want) = result {
            if cm.target_type != *want {
                return Err(rule(
                    code,
                    format!(
                        "{what} `{}` returns {}, it needs {}",
                        cm.name,
                        cm.target_type.display_name(),
                        want.display_name()
                    ),
                    cm.span,
                ));
            }
        }
        // VER04y Decision 8 (no assumption over inputs) and 4.2 (`step` is total): a model a
        // row names takes every value of its parameter types, so a refinement
        // (`e: AccIn | e.add`) would be an assumption that is silently dropped.  Only the
        // named model is looked at; the models it calls are not (an open question).
        if let Some(decl) = self.models.get(cm.name.as_str()) {
            if let Some(p) = decl.params.iter().find(|p| p.refinement.is_some()) {
                return Err(rule(
                    code,
                    format!(
                        "{what} `{}`: parameter `{}` carries a refinement; a machine model takes every value of its type",
                        cm.name, p.name
                    ),
                    p.span,
                ));
            }
        }
        Ok(())
    }

    // ── 2. machines ─────────────────────────────────────────────────────────

    /// Pass 5b: check every `machine`, then every `refines`.
    pub(super) fn check_machines(
        &mut self,
        checked: &BTreeMap<String, CheckedModel>,
    ) -> Result<CheckedMachineSet, CheckerError> {
        let mut machines = BTreeMap::new();
        for d in self.machine_decls.clone() {
            let m = self.check_one_machine(d, checked)?;
            machines.insert(m.name.clone(), m);
        }
        let mut refinements = BTreeMap::new();
        for d in self.refines_decls.clone() {
            let r = self.check_one_refines(d, &machines, checked)?;
            refinements.insert(r.name.clone(), r);
        }
        Ok((machines, refinements))
    }

    /// The rules of VER04y 4.3 for one `machine`.
    ///
    /// ```text
    ///   rows        each of state, inputs, init, step once; inv and out at most once
    ///   state       a type that is a hardware value, <= max_state_bits leaf bits
    ///   inputs      a type that is a hardware value, <= max_io_bits leaf bits
    ///   init        model (s: State) -> Bool
    ///   step        model (s: State, e: Inputs) -> State
    ///   inv         model (s: State) -> Bool
    ///   out         model (s: State) -> any hardware value, <= max_io_bits leaf bits
    /// ```
    fn check_one_machine(
        &mut self,
        d: &'a MachineDecl<'a>,
        checked: &BTreeMap<String, CheckedModel>,
    ) -> Result<CheckedMachine, CheckerError> {
        const KINDS: [MachineRowKind; 6] = [
            MachineRowKind::State,
            MachineRowKind::Inputs,
            MachineRowKind::Init,
            MachineRowKind::Step,
            MachineRowKind::Inv,
            MachineRowKind::Out,
        ];
        let mut slots: [Option<&'a MachineRow<'a>>; 6] = [None; 6];
        for row in &d.rows {
            self.charge_work(row.span)?;
            // `KINDS` lists every variant, so the position always exists.
            let i = KINDS.iter().position(|k| *k == row.kind).unwrap_or(0);
            once(
                &mut slots[i],
                row,
                row.kind.word(),
                DiagnosticCode::W0815,
                row.span,
            )?;
        }
        for (i, required) in [true, true, true, true, false, false].iter().enumerate() {
            if *required && slots[i].is_none() {
                return Err(w0815(
                    format!(
                        "machine `{}` is missing its `{}` row",
                        d.name,
                        KINDS[i].word()
                    ),
                    d.span,
                ));
            }
        }
        // The four required rows are present (checked above), so these never fail.
        let row = |i: usize| slots[i].ok_or_else(|| w0815("missing row", d.span));
        let (state_row, inputs_row, init_row, step_row) = (row(0)?, row(1)?, row(2)?, row(3)?);

        let state = self.machine_type_row(state_row.name, state_row.span)?;
        let state_limit = self.machine_limits.max_state_bits;
        self.ft_check(&state, state_limit, "the state type", state_row.span)?;
        let inputs = self.machine_type_row(inputs_row.name, inputs_row.span)?;
        let io_limit = self.machine_limits.max_io_bits;
        self.ft_check(&inputs, io_limit, "the inputs type", inputs_row.span)?;

        let model_sig = |this: &mut Self,
                         r: &'a MachineRow<'a>,
                         params: &[&Type],
                         result: Option<&Type>|
         -> Result<CheckedModel, CheckerError> {
            let decl = this.machine_model_row(r.name, DiagnosticCode::W0815, r.span)?;
            let cm = checked
                .get(decl.name)
                .ok_or_else(|| w0815(format!("`{}` is not a model", r.name), r.span))?
                .clone();
            this.machine_signature(
                &cm,
                &format!("`{}` model", r.kind.word()),
                params,
                result,
                DiagnosticCode::W0815,
            )?;
            Ok(cm)
        };
        model_sig(self, init_row, &[&state], Some(&Type::Bool))?;
        model_sig(self, step_row, &[&state, &inputs], Some(&state))?;
        if let Some(r) = slots[4] {
            model_sig(self, r, &[&state], Some(&Type::Bool))?;
        }
        let out_cm = match slots[5] {
            Some(r) => Some(model_sig(self, r, &[&state], None)?),
            None => None,
        };

        let mut records = BTreeMap::new();
        self.collect_records(&state, &mut records);
        self.collect_records(&inputs, &mut records);

        Ok(CheckedMachine {
            records,
            name: d.name.to_string(),
            state_layout: self.layout_of(&state, state_row.span)?,
            input_layout: self.layout_of(&inputs, inputs_row.span)?,
            out_layout: match &out_cm {
                Some(cm) => self.layout_of(&cm.target_type, cm.span)?,
                None => Vec::new(),
            },
            out: out_cm.as_ref().map(|cm| cm.target_type.clone()),
            state,
            inputs,
            init: init_row.name.to_string(),
            step: step_row.name.to_string(),
            inv: slots[4].map(|r| r.name.to_string()),
            out_model: slots[5].map(|r| r.name.to_string()),
            span: d.span,
        })
    }

    // ── 3. refines ──────────────────────────────────────────────────────────

    /// The machine a `refines` row names: unknown is W0202, a name that is not a
    /// machine is W0816 (VER04y 5.4).
    fn refines_machine<'m>(
        &self,
        name: &str,
        machines: &'m BTreeMap<String, CheckedMachine>,
        span: (usize, usize),
    ) -> Result<&'m CheckedMachine, CheckerError> {
        if let Some(m) = machines.get(name) {
            return Ok(m);
        }
        if self.is_non_model_name(name) || self.models.contains_key(name) {
            return Err(w0816(format!("`{name}` is not a machine"), span));
        }
        Err(CheckerError {
            code: DiagnosticCode::W0202,
            kind: CheckerErrorKind::UnboundName(name.to_string()),
            span,
        })
    }

    /// The checked signature of the model a `refines` row names.
    fn refines_model(
        &mut self,
        word: &str,
        name: &'a str,
        span: (usize, usize),
        checked: &BTreeMap<String, CheckedModel>,
        params: &[&Type],
        result: &Type,
    ) -> Result<CheckedModel, CheckerError> {
        let decl = self.machine_model_row(name, DiagnosticCode::W0816, span)?;
        let cm = checked
            .get(decl.name)
            .ok_or_else(|| w0816(format!("`{name}` is not a model"), span))?
            .clone();
        self.machine_signature(
            &cm,
            &format!("`{word}` model"),
            params,
            Some(result),
            DiagnosticCode::W0816,
        )?;
        Ok(cm)
    }

    /// The rules of VER04y 5.4 for one `refines`.  See the module documentation for
    /// `abs`; the row rules are in the table of the specification.
    fn check_one_refines(
        &mut self,
        d: &'a RefinesDecl<'a>,
        machines: &BTreeMap<String, CheckedMachine>,
        checked: &BTreeMap<String, CheckedModel>,
    ) -> Result<CheckedRefines, CheckerError> {
        type Named<'n> = (&'n str, (usize, usize));
        let mut impl_s: Option<Named<'a>> = None;
        let mut spec_s: Option<Named<'a>> = None;
        let mut abs_s: Option<Named<'a>> = None;
        let mut inv_s: Option<Named<'a>> = None;
        let mut bnd_s: Option<Named<'a>> = None;
        let mut steps_s: Option<(u64, (usize, usize))> = None;
        let mut controls: Vec<(String, (usize, usize))> = Vec::new();
        let (mut ext, mut done, mut obs): (
            BTreeMap<u64, Named<'a>>,
            BTreeMap<u64, Named<'a>>,
            BTreeMap<u64, Named<'a>>,
        ) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());

        let w16 = DiagnosticCode::W0816;
        for row in &d.rows {
            self.charge_work(row.span())?;
            match row {
                RefinesRow::Impl { name, span } => {
                    once(&mut impl_s, (*name, *span), "impl", w16, *span)?
                }
                RefinesRow::Spec { name, span } => {
                    once(&mut spec_s, (*name, *span), "spec", w16, *span)?
                }
                RefinesRow::Abs { name, span } => {
                    once(&mut abs_s, (*name, *span), "abs", w16, *span)?
                }
                RefinesRow::Inv { name, span } => {
                    once(&mut inv_s, (*name, *span), "inv", w16, *span)?
                }
                RefinesRow::Boundary { name, span } => {
                    once(&mut bnd_s, (*name, *span), "boundary", w16, *span)?
                }
                RefinesRow::Steps { value, span } => {
                    once(&mut steps_s, (*value, *span), "steps", w16, *span)?
                }
                RefinesRow::Control { paths, .. } => {
                    for p in paths {
                        self.charge_work(p.span)?;
                        controls.push((p.segments.join("."), p.span));
                    }
                }
                RefinesRow::Ext { index, name, span } => {
                    if ext.insert(*index, (*name, *span)).is_some() {
                        return Err(w0816(format!("`ext {index}` is given twice"), *span));
                    }
                }
                RefinesRow::Done { index, name, span } => {
                    if done.insert(*index, (*name, *span)).is_some() {
                        return Err(w0816(format!("`done {index}` is given twice"), *span));
                    }
                }
                RefinesRow::Obs { index, name, span } => {
                    if obs.insert(*index, (*name, *span)).is_some() {
                        return Err(w0816(format!("`obs {index}` is given twice"), *span));
                    }
                }
            }
        }
        let missing = |word: &str| {
            w0816(
                format!("claim `{}` is missing its `{word}` row", d.name),
                d.span,
            )
        };
        let impl_row = impl_s.ok_or_else(|| missing("impl"))?;
        let spec_row = spec_s.ok_or_else(|| missing("spec"))?;
        let abs_row = abs_s.ok_or_else(|| missing("abs"))?;
        let (steps_value, steps_span) = steps_s.ok_or_else(|| missing("steps"))?;

        // `steps K`: 1 <= K <= the limit.  Read first, because every index rule below
        // is a rule about K.
        let max_steps = self.machine_limits.max_steps;
        if steps_value == 0 || steps_value > u64::from(max_steps) {
            return Err(w0816(
                format!("`steps {steps_value}` is outside 1..={max_steps}"),
                steps_span,
            ));
        }
        let k = steps_value as u32;
        for (word, map) in [("ext", &ext), ("done", &done), ("obs", &obs)] {
            for (index, (_, span)) in map {
                if *index == 0 || *index > u64::from(k) {
                    return Err(w0816(format!("`{word} {index}` is outside 1..={k}"), *span));
                }
            }
        }

        let imp = self.refines_machine(impl_row.0, machines, impl_row.1)?;
        let spc = self.refines_machine(spec_row.0, machines, spec_row.1)?;
        if imp.name == spc.name {
            return Err(w0816(
                format!("`impl` and `spec` name the same machine `{}`", imp.name),
                impl_row.1,
            ));
        }
        let (is_ty, ii_ty, io_ty) = (&imp.state, &imp.inputs, imp.out.as_ref());
        let (as_ty, ai_ty) = (&spc.state, &spc.inputs);

        // The required indexed rows (VER04y 5.1 table).
        if k > 1 {
            for i in 1..=u64::from(k) {
                if !ext.contains_key(&i) {
                    return Err(missing(&format!("ext {i}")));
                }
                if !done.contains_key(&i) {
                    return Err(missing(&format!("done {i}")));
                }
            }
        }
        match io_ty {
            Some(_) => {
                for i in 1..=u64::from(k) {
                    if !obs.contains_key(&i) {
                        return Err(missing(&format!("obs {i}")));
                    }
                }
            }
            None => {
                if let Some((_, (_, span))) = obs.iter().next() {
                    return Err(w0816(
                        format!(
                            "`obs` row, but machine `{}` has no `out` row to observe",
                            imp.name
                        ),
                        *span,
                    ));
                }
            }
        }
        if k == 1 && ext.is_empty() && ii_ty != ai_ty {
            return Err(w0816(
                "`ext 1` is required when the implementation and specification inputs differ",
                d.span,
            ));
        }

        // The models, each against the signature VER04y 5.1 gives it.  The arities are
        // the causality rule of 5.2: `ext k` and `done k` read k impl inputs, `obs k`
        // reads k-1, so no row can read an input of a later clock.
        let abs_cm = self.refines_model("abs", abs_row.0, abs_row.1, checked, &[is_ty], as_ty)?;
        if let Some((n, sp)) = inv_s {
            self.refines_model("inv", n, sp, checked, &[is_ty], &Type::Bool)?;
        }
        if let Some((n, sp)) = bnd_s {
            self.refines_model("boundary", n, sp, checked, &[is_ty], &Type::Bool)?;
        }
        for (index, (n, sp)) in &ext {
            let params: Vec<&Type> = vec![ii_ty; *index as usize];
            self.refines_model("ext", n, *sp, checked, &params, ai_ty)?;
        }
        for (index, (n, sp)) in &done {
            let mut params: Vec<&Type> = vec![as_ty];
            params.extend(std::iter::repeat_n(ii_ty, *index as usize));
            self.refines_model("done", n, *sp, checked, &params, &Type::Bool)?;
        }
        if let Some(out_ty) = io_ty {
            for (index, (n, sp)) in &obs {
                let mut params: Vec<&Type> = vec![as_ty];
                params.extend(std::iter::repeat_n(ii_ty, *index as usize - 1));
                self.refines_model("obs", n, *sp, checked, &params, out_ty)?;
            }
        }

        // `control`: each path names a leaf of the implementation state, once.
        let by_path: HashMap<&str, usize> = imp
            .state_layout
            .iter()
            .enumerate()
            .map(|(i, l)| (l.path.as_str(), i))
            .collect();
        let mut control_leaf: Vec<bool> = vec![false; imp.state_layout.len()];
        for (path, span) in &controls {
            self.charge_work(*span)?;
            let Some(&leaf) = by_path.get(path.as_str()) else {
                return Err(w0816(
                    format!(
                        "`control {path}` names no leaf of the implementation state `{}`",
                        is_ty.display_name()
                    ),
                    *span,
                ));
            };
            if control_leaf[leaf] {
                return Err(w0816(format!("`control {path}` is given twice"), *span));
            }
            control_leaf[leaf] = true;
        }

        let abs_map = self.analyze_abs(&abs_cm, abs_row.1, imp, spc, &control_leaf)?;

        let names = |m: &BTreeMap<u64, Named<'a>>| -> BTreeMap<u32, String> {
            m.iter()
                .map(|(i, (n, _))| (*i as u32, (*n).to_string()))
                .collect()
        };
        Ok(CheckedRefines {
            name: d.name.to_string(),
            impl_machine: imp.name.clone(),
            spec_machine: spc.name.clone(),
            abs: abs_row.0.to_string(),
            steps: k,
            inv: inv_s.map(|(n, _)| n.to_string()),
            boundary: bnd_s.map(|(n, _)| n.to_string()),
            control: controls.into_iter().map(|(p, _)| p).collect(),
            ext: names(&ext),
            done: names(&done),
            obs: names(&obs),
            abs_map,
            span: d.span,
        })
    }

    // ── `abs`: the abstract evaluation ──────────────────────────────────────

    /// Read the wiring of `abs` and apply the coverage, completeness and granularity
    /// rules of VER04y 5.3.  Returns, for each flat bit of the spec state, the flat
    /// bit of the impl state that feeds it.
    ///
    /// ```text
    ///   1. every form of the body is wiring                     else W0816 (the form)
    ///   2. each spec bit has one source                         else W0816 (no source)
    ///   3. no impl bit feeds two spec bits                      else W0816 (fed twice)
    ///   4. an impl leaf is read wholly, not at all, or control  else W0816
    ///        read in part                  "split the leaf"
    ///        read and also `control`       "control leaf read by abs"
    ///        neither read nor `control`    "state bit accounted for by nothing"
    /// ```
    fn analyze_abs(
        &mut self,
        abs: &CheckedModel,
        abs_span: (usize, usize),
        imp: &CheckedMachine,
        spc: &CheckedMachine,
        control_leaf: &[bool],
    ) -> Result<Vec<u32>, CheckerError> {
        // `abs` was found among the models with a body, and its signature checked.
        let decl = self
            .models
            .get(abs.name.as_str())
            .copied()
            .ok_or_else(|| w0816("`abs` is not a model", abs_span))?;
        let body = decl
            .body
            .as_ref()
            .ok_or_else(|| w0816("`abs` has no body", abs_span))?;
        let param = abs
            .params
            .first()
            .map(|(n, _)| n.clone())
            .ok_or_else(|| w0816("`abs` takes no parameter", abs_span))?;

        let mut next = 0u32;
        let pw = self.param_wire(&imp.state, &mut next, 0);
        let result = self.wire_eval(body, &param, &pw, 0)?;
        let mut sources = Vec::new();
        result.flatten_into(&mut sources);

        let impl_bits: u32 = imp.state_layout.iter().map(|l| l.width).sum();
        let spec_bits: u32 = spc.state_layout.iter().map(|l| l.width).sum();
        // VER04y 14 "a spec bit with no source".  Not reachable from source text today (source
        // text gets W0301 from the constructor's arity first), and so tested on this function
        // with a hand-built specification machine: the signature check has already forced `abs`'s result type to be
        // the specification state type, every wiring form (`.field`, `extract`, `concat`,
        // `bit`, record and tuple construction) is width-preserving under the typechecker, and
        // a literal, an operator or a call is refused as a non-wiring form before this point.
        // So `sources.len() == spec_bits` holds by typing.  The test stays as a fail-closed
        // guard against a typechecker bug: a short list would otherwise be read as "fewer spec
        // bits" and could accept a map that leaves a spec bit unsourced.
        if sources.len() != spec_bits as usize {
            return Err(w0816(
                format!(
                    "`abs` produces {} bits, the specification state has {spec_bits}: a spec bit has no source",
                    sources.len()
                ),
                abs_span,
            ));
        }
        let leaf_at = |bit: u32| -> usize {
            imp.state_layout
                .iter()
                .position(|l| bit >= l.offset && bit < l.offset + l.width)
                .unwrap_or(0)
        };
        let shown = |path: &str| {
            if path.is_empty() {
                "<state>".to_string()
            } else {
                path.to_string()
            }
        };
        let mut seen = vec![false; impl_bits as usize];
        for src in &sources {
            self.charge_work(abs_span)?;
            let slot = seen
                .get_mut(*src as usize)
                .ok_or_else(|| w0816("`abs` reads a bit the state does not have", abs_span))?;
            if *slot {
                let l = &imp.state_layout[leaf_at(*src)];
                return Err(w0816(
                    format!(
                        "implementation bit {} of `{}` feeds two specification bits",
                        src - l.offset,
                        shown(&l.path)
                    ),
                    abs_span,
                ));
            }
            *slot = true;
        }
        for (i, leaf) in imp.state_layout.iter().enumerate() {
            let read = (leaf.offset..leaf.offset + leaf.width)
                .filter(|b| seen[*b as usize])
                .count() as u32;
            let name = shown(&leaf.path);
            if control_leaf[i] && read > 0 {
                return Err(w0816(
                    format!("`control {name}` is read by `abs`: a control leaf must not be mapped"),
                    abs_span,
                ));
            }
            if !control_leaf[i] && read == 0 {
                return Err(w0816(
                    format!("state bit accounted for by nothing: `{name}` is neither read by `abs` nor listed in `control`"),
                    abs_span,
                ));
            }
            if read != 0 && read != leaf.width {
                return Err(w0816(
                    format!(
                        "`abs` reads {read} of the {} bits of `{name}`: split the leaf (declare two fields)",
                        leaf.width
                    ),
                    abs_span,
                ));
            }
        }
        Ok(sources)
    }

    /// The abstract value of the whole implementation state: bit `i` is sourced from
    /// impl bit `i`.  The type has been through `ft_check`, so the walk is bounded.
    fn param_wire(&self, ty: &Type, next: &mut u32, level: usize) -> Wire {
        let leaf = |n: u32, next: &mut u32| {
            let v: Vec<u32> = (*next..*next + n).collect();
            *next += n;
            Wire::Leaf(v)
        };
        if level > MAX_FT_DEPTH {
            return Wire::Leaf(Vec::new());
        }
        match ty {
            Type::Bool => leaf(1, next),
            Type::Bits(n) => leaf(*n, next),
            Type::Tuple(ts) => Wire::Agg(
                ts.iter()
                    .enumerate()
                    .map(|(i, t)| (i.to_string(), self.param_wire(t, next, level + 1)))
                    .collect(),
            ),
            Type::Adt(name) => match self.adts.get(name).filter(|a| a.is_record) {
                Some(adt) => Wire::Agg(
                    adt.ctors[0]
                        .fields
                        .iter()
                        .map(|(f, t)| (f.clone(), self.param_wire(t, next, level + 1)))
                        .collect(),
                ),
                None => Wire::Leaf(Vec::new()),
            },
            _ => Wire::Leaf(Vec::new()),
        }
    }

    /// Evaluate one expression of `abs` abstractly (module doc, section 3).
    fn wire_eval(
        &mut self,
        e: &Expression<'a>,
        param: &str,
        pw: &Wire,
        depth: usize,
    ) -> Result<Wire, CheckerError> {
        let span = body_span(e);
        if depth >= MAX_WIRE_DEPTH {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::DepthBudgetExceeded,
                span,
            });
        }
        self.charge_work_n(1, span)?;
        let not_wiring = |what: &str| {
            w0816(
                format!("`abs` must be wiring only: {what} is not wiring"),
                span,
            )
        };
        match e {
            Expression::Grouped { inner, .. } => self.wire_eval(inner, param, pw, depth + 1),
            Expression::Project { base, key, .. } => {
                let b = self.wire_eval(base, param, pw, depth + 1)?;
                let key = match key {
                    ProjKey::Field(f) => (*f).to_string(),
                    ProjKey::Index(i) => i.to_string(),
                };
                self.wire_field(&b, &key, span)
            }
            Expression::Tuple { elements, .. } => {
                let mut fields = Vec::with_capacity(elements.len());
                for (i, x) in elements.iter().enumerate() {
                    fields.push((i.to_string(), self.wire_eval(x, param, pw, depth + 1)?));
                }
                self.bounded(Wire::Agg(fields), span)
            }
            Expression::Reference {
                name, widths, args, ..
            } => {
                let first = name.segments.first().copied().unwrap_or("");
                // `s`, `s.f`, `s.f.g`: the parameter, then fields.
                if args.is_none() && widths.is_empty() {
                    if first == param {
                        let mut w = pw.clone();
                        self.charge_work_n(w.size(), span)?;
                        for seg in &name.segments[1..] {
                            w = self.wire_field(&w, seg, span)?;
                        }
                        return Ok(w);
                    }
                    return Err(not_wiring(&format!(
                        "the name `{}`",
                        name.segments.join(".")
                    )));
                }
                if name.segments.len() != 1 {
                    return Err(not_wiring(&format!("`{}`", name.segments.join("."))));
                }
                let list: &[Expression<'a>] = args.as_deref().unwrap_or(&[]);
                match first {
                    "extract" => self.wire_extract(widths, list, param, pw, depth, span),
                    "concat" if list.len() == 2 && widths.is_empty() => {
                        let a = self.wire_eval(&list[0], param, pw, depth + 1)?;
                        let b = self.wire_eval(&list[1], param, pw, depth + 1)?;
                        match (a, b) {
                            (Wire::Leaf(hi), Wire::Leaf(mut lo)) => {
                                lo.extend(hi);
                                self.bounded(Wire::Leaf(lo), span)
                            }
                            _ => Err(not_wiring("`concat` of an aggregate")),
                        }
                    }
                    "bit" if list.len() == 2 && widths.is_empty() => {
                        let w = self.wire_eval(&list[0], param, pw, depth + 1)?;
                        let Wire::Leaf(v) = w else {
                            return Err(not_wiring("`bit` of an aggregate"));
                        };
                        let index = match &list[1] {
                            Expression::Literal {
                                lit: Literal::Int(i),
                                ..
                            } => *i,
                            _ => {
                                return Err(not_wiring("`bit` with an index that is not a literal"))
                            }
                        };
                        match usize::try_from(index).ok().and_then(|i| v.get(i)) {
                            Some(src) => Ok(Wire::Leaf(vec![*src])),
                            None => Err(w0816(
                                format!(
                                    "`bit(_, {index})` is beyond the {} bit width: that is the constant false, a literal in disguise",
                                    v.len()
                                ),
                                span,
                            )),
                        }
                    }
                    "set" => Err(not_wiring("`set`")),
                    ctor if self.ctor_index.contains_key(ctor) => {
                        let (tname, _) = self.ctor_index[ctor].clone();
                        let fields: Vec<String> =
                            match self.adts.get(&tname).filter(|a| a.is_record) {
                                Some(adt) => {
                                    adt.ctors[0].fields.iter().map(|(f, _)| f.clone()).collect()
                                }
                                None => return Err(not_wiring("a variant constructor")),
                            };
                        if fields.len() != list.len() {
                            return Err(not_wiring(
                                "a constructor with the wrong number of arguments",
                            ));
                        }
                        let mut out = Vec::with_capacity(fields.len());
                        for (f, x) in fields.into_iter().zip(list) {
                            out.push((f, self.wire_eval(x, param, pw, depth + 1)?));
                        }
                        self.bounded(Wire::Agg(out), span)
                    }
                    other if self.models.contains_key(other) => Err(not_wiring(&format!(
                        "the call of model `{other}` (inline the wiring)"
                    ))),
                    other => Err(not_wiring(&format!("`{other}`"))),
                }
            }
            Expression::Literal { .. } => Err(not_wiring("a literal")),
            Expression::Binary { .. } | Expression::Unary { .. } => {
                Err(w0816("arithmetic in `abs`: only wiring is allowed", span))
            }
            Expression::Conditional { .. } => Err(not_wiring("`if`")),
            Expression::Match { .. } => Err(not_wiring("`match`")),
            Expression::Quantified { .. } => Err(not_wiring("a quantifier")),
            Expression::List { .. } => Err(not_wiring("a list")),
        }
    }

    /// `extract<hi,lo>(w)`: the sources at positions `lo..=hi`.
    fn wire_extract(
        &mut self,
        widths: &[Width<'a>],
        list: &[Expression<'a>],
        param: &str,
        pw: &Wire,
        depth: usize,
        span: (usize, usize),
    ) -> Result<Wire, CheckerError> {
        let bad = || w0816("`abs` must be wiring only: malformed `extract`", span);
        let (Some(Width::Literal(hi)), Some(Width::Literal(lo)), 2, 1) =
            (widths.first(), widths.get(1), widths.len(), list.len())
        else {
            return Err(bad());
        };
        let Wire::Leaf(v) = self.wire_eval(&list[0], param, pw, depth + 1)? else {
            return Err(bad());
        };
        if lo > hi || *hi >= v.len() as u64 {
            return Err(w0816(
                format!(
                    "`extract<{hi},{lo}>` is outside the {} bit width of its operand",
                    v.len()
                ),
                span,
            ));
        }
        Ok(Wire::Leaf(v[*lo as usize..=*hi as usize].to_vec()))
    }

    /// The field or component `key` of an aggregate wire.
    fn wire_field(
        &mut self,
        w: &Wire,
        key: &str,
        span: (usize, usize),
    ) -> Result<Wire, CheckerError> {
        match w {
            Wire::Agg(fs) => match fs.iter().find(|(k, _)| k == key) {
                Some((_, sub)) => {
                    self.charge_work_n(sub.size(), span)?;
                    Ok(sub.clone())
                }
                None => Err(w0816(
                    format!("`abs` reads `.{key}`, which names no field"),
                    span,
                )),
            },
            Wire::Leaf(_) => Err(w0816(
                format!("`abs` reads `.{key}` of a value that has no fields"),
                span,
            )),
        }
    }

    /// Refuse a wire wider than any state may be: a body that builds ever larger
    /// copies of the state (`R(s, s, s, ...)` nested) would otherwise cost a copy per
    /// node, and could never cover a spec state anyway (a source may feed one bit).
    fn bounded(&mut self, w: Wire, span: (usize, usize)) -> Result<Wire, CheckerError> {
        let size = w.size();
        self.charge_work_n(size, span)?;
        if size > STATE_BITS_CEILING as usize {
            return Err(w0816(
                format!("`abs` builds a wire of {size} bits, more than any state has"),
                span,
            ));
        }
        Ok(w)
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests for the checks no source text can reach: the AST is public, so the
    //! checker does not trust the parser's arities.
    use super::*;
    use crate::layout::{capture_layout, LayoutLimits};
    use crate::parser::Declaration;
    use crate::parser::{parse_hardware_document, ParserLimits};
    use crate::source::{SourceDocument, SourceLimits};

    fn with_checker<R>(f: impl FnOnce(&mut Checker<'_>) -> R) -> R {
        let src = "warrant t v1 profile machine\n  model m(a: Bool) -> Bool = a\n";
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
        let mut c = Checker::new_hardware(&file, CheckerLimits::default());
        f(&mut c)
    }

    /// VER04y 3.2: a record of no fields, a record of 33, a tuple of one or of nine are not
    /// hardware values, and are refused without a panic or an out-of-range index.
    #[test]
    fn a_hand_built_aggregate_outside_the_arities_is_w0817() {
        with_checker(|c| {
            let bit = Type::Bits(1);
            let nine = Type::Tuple(vec![bit.clone(); 9]);
            let one = Type::Tuple(vec![bit.clone()]);
            let none = Type::Tuple(Vec::new());
            for t in [nine, one, none] {
                let e = c.ft_info(&t, 0, (0, 0)).unwrap_err();
                assert_eq!(e.code, DiagnosticCode::W0817, "{t:?}");
            }
            assert!(c
                .ft_info(&Type::Tuple(vec![bit.clone(); 8]), 0, (0, 0))
                .is_ok());
            assert!(c
                .ft_info(&Type::Tuple(vec![bit.clone(); 2]), 0, (0, 0))
                .is_ok());
            // The record path is the same function with 1..=32.
            let e = c
                .aggregate_info(std::iter::empty(), 0, 1..=32, 0, (0, 0))
                .unwrap_err();
            assert_eq!(e.code, DiagnosticCode::W0817);
            assert!(e.to_string().contains("0 components"), "{e}");
            let keys: Vec<String> = (0..33).map(|i| format!("f{i}")).collect();
            let e = c
                .aggregate_info(
                    keys.iter().map(|k| (&bit, k.as_str())),
                    33,
                    1..=32,
                    0,
                    (0, 0),
                )
                .unwrap_err();
            assert_eq!(e.code, DiagnosticCode::W0817);
        });
    }

    // ── the abstract evaluator on forms the typechecker would have refused ────────
    //
    // `abs` bodies reach `wire_eval` only after typechecking, so most refusals below are
    // fail-closed guards.  The functions are driven directly on parsed (never checked)
    // bodies: a guard no source text can reach is still a guard that must refuse.

    /// Parse `models`, catalogue them, and evaluate the last model's body as wiring with
    /// parameter `s` bound to `pw`.
    fn eval_last(models: &str, pw: Wire) -> Result<Wire, CheckerError> {
        let src = format!("warrant t v1 profile machine\n{models}");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
            .unwrap_or_else(|e| panic!("{}\n{src}", e.code()));
        let mut c = Checker::new_hardware(&file, CheckerLimits::default());
        c.catalog_declarations().unwrap();
        c.resolve_type_aliases().unwrap();
        c.resolve_adts().unwrap();
        let body = file
            .declarations
            .iter()
            .rev()
            .find_map(|d| match d {
                Declaration::Model(m) => m.body.as_ref(),
                _ => None,
            })
            .unwrap();
        c.wire_eval(body, "s", &pw, 0)
    }

    fn agg() -> Wire {
        Wire::Agg(vec![
            ("a".to_string(), Wire::Leaf(vec![0, 1])),
            ("b".to_string(), Wire::Leaf(vec![2])),
        ])
    }

    fn leaf4() -> Wire {
        Wire::Leaf(vec![0, 1, 2, 3])
    }

    fn refused(models: &str, pw: Wire, code: DiagnosticCode, text: &str) {
        let e = eval_last(models, pw).unwrap_err();
        assert_eq!(e.code, code, "{models}: {e}");
        assert!(e.to_string().contains(text), "{models}: {e} lacks {text}");
    }

    /// VER04y 5.3: the wiring forms that are *allowed*, as wires.
    #[test]
    fn the_allowed_wiring_forms_evaluate_to_their_sources() {
        let m = |body: &str| format!("  model f(s: Bits<4>) -> Bits<4> = {body}\n");
        assert_eq!(
            eval_last(&m("extract<2,1>(s)"), leaf4()).unwrap(),
            Wire::Leaf(vec![1, 2])
        );
        // `concat(a, b)`: b is the low part, so its sources come first.
        assert_eq!(
            eval_last(&m("concat(extract<1,0>(s), extract<3,2>(s))"), leaf4()).unwrap(),
            Wire::Leaf(vec![2, 3, 0, 1])
        );
        assert_eq!(
            eval_last(&m("bit(s, 3)"), leaf4()).unwrap(),
            Wire::Leaf(vec![3])
        );
        // A projection of a grouped (non-name) base: `(s).a`.
        assert_eq!(
            eval_last(&m("(s).a"), agg()).unwrap(),
            Wire::Leaf(vec![0, 1])
        );
        assert_eq!(
            eval_last(
                &m("(s).1"),
                Wire::Agg(vec![
                    ("0".into(), leaf4()),
                    ("1".into(), Wire::Leaf(vec![9]))
                ])
            )
            .unwrap(),
            Wire::Leaf(vec![9])
        );
    }

    /// VER04y 5.3 / 14: every other form is W0816, and a hand-built malformation is too.
    #[test]
    fn the_forbidden_wiring_forms_and_malformed_calls_are_w0816() {
        let m = |body: &str| format!("  model f(s: Bits<4>) -> Bits<4> = {body}\n");
        let w = DiagnosticCode::W0816;
        refused(&m("concat(s, s)"), agg(), w, "`concat` of an aggregate");
        refused(&m("bit(s, 1)"), agg(), w, "`bit` of an aggregate");
        refused(&m("bit(s, s)"), leaf4(), w, "not a literal");
        refused(&m("bit(s, 9)"), leaf4(), w, "beyond the 4 bit width");
        refused(&m("extract<9,0>(s)"), leaf4(), w, "outside the 4 bit width");
        refused(&m("extract<1,2>(s)"), leaf4(), w, "outside the 4 bit width");
        refused(&m("extract<1,0>(s)"), agg(), w, "malformed `extract`");
        refused(&m("extract<1>(s)"), leaf4(), w, "malformed `extract`");
        refused(&m("(s).zz"), agg(), w, "names no field");
        refused(&m("(s).a"), leaf4(), w, "has no fields");
        refused(&m("t"), leaf4(), w, "the name `t`");
        refused(&m("s.a.b"), agg(), w, "has no fields");
        refused(&m("g.h(s)"), leaf4(), w, "`g.h`");
        refused(&m("mystery(s)"), leaf4(), w, "`mystery`");
        refused(&m("[s]"), leaf4(), w, "a list");
    }

    /// A record constructor is wiring when it is given one argument per field, and
    /// not when the arity is off or the constructor is a variant's.
    #[test]
    fn record_and_variant_constructors_in_abs() {
        let w = DiagnosticCode::W0816;
        let rec = "  record R(a: Bits<2>, b: Bits<2>)\n";
        let ok = format!("{rec}  model f(s: Bits<4>) -> R = R(extract<1,0>(s), extract<3,2>(s))\n");
        assert_eq!(
            eval_last(&ok, leaf4()).unwrap(),
            Wire::Agg(vec![
                ("a".into(), Wire::Leaf(vec![0, 1])),
                ("b".into(), Wire::Leaf(vec![2, 3]))
            ])
        );
        let short = format!("{rec}  model f(s: Bits<4>) -> R = R(s)\n");
        refused(&short, leaf4(), w, "the wrong number of arguments");
        let var =
            "  variant V = P(a: Bits<2>) | Q\n  model f(s: Bits<4>) -> V = P(extract<1,0>(s))\n";
        refused(var, leaf4(), w, "a variant constructor");
    }

    /// A body that builds a wire wider than any state is refused, not copied for ever.
    #[test]
    fn an_oversize_wire_is_refused() {
        let big = Wire::Leaf((0..1000).collect());
        refused(
            "  model f(s: Bits<4>) -> Bits<4> = concat(s, s)\n",
            big,
            DiagnosticCode::W0816,
            "more than any state has",
        );
    }

    /// `param_wire` is bounded on a type the walk would have refused first.
    #[test]
    fn param_wire_stops_at_the_depth_bound_and_on_unflattenable_types() {
        with_checker(|c| {
            let mut ty = Type::Bits(1);
            for _ in 0..8 {
                ty = Type::Tuple(vec![ty.clone(), ty]);
            }
            // 8 doublings would be 256 leaves, but the walk stops at MAX_FT_DEPTH.
            let mut next = 0;
            let w = c.param_wire(&ty, &mut next, 0);
            assert!(w.size() < 256, "{}", w.size());
            let mut next = 0;
            assert_eq!(
                c.param_wire(&Type::Int, &mut next, 0),
                Wire::Leaf(Vec::new())
            );
            let mut next = 0;
            assert_eq!(
                c.param_wire(&Type::Adt("Nope".into()), &mut next, 0),
                Wire::Leaf(Vec::new())
            );
        });
    }

    /// The work budget stops the machine pass part-way: a sweep of budgets over a real
    /// claim is Ok or W0602 at every step, never a panic, and W0602 is reached inside the
    /// pass (VER04y 14 "budgets").
    #[test]
    fn a_sweep_of_work_budgets_is_ok_or_w0602() {
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../specs/fixtures/warrant-profile-machine-v1/pos-refines-two-clock.warrant"
        ))
        .unwrap();
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
        let mut first_ok = None;
        for max_work in 1..4000usize {
            let limits = CheckerLimits {
                max_work,
                ..CheckerLimits::default()
            };
            match crate::checker::check_hardware_with_machine_limits(
                &file,
                limits,
                MachineLimits::default(),
            ) {
                Ok(_) => {
                    first_ok = Some(max_work);
                    break;
                }
                Err(e) => assert_eq!(e.code, DiagnosticCode::W0602, "{max_work}: {e}"),
            }
        }
        assert!(first_ok.is_some(), "the claim checks within 4000 units");
    }

    /// VER04y 14 "a spec bit with no source": `abs` is handed a specification state one bit
    /// wider than what it builds, which no checked source can do, and the completeness guard
    /// refuses it.
    #[test]
    fn a_hand_built_specification_bit_with_no_source_is_w0816() {
        let src = "warrant t v1 profile machine\n  record C(n: Bits<4>)\n  record E(en: Bool)\n  model step(s: C, e: E) -> C = s\n  model init(s: C) -> Bool = true\n  model wire(s: C) -> C = C(s.n)\n  machine A:\n    state C\n    inputs E\n    init init\n    step step\n";
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
        let module = Checker::new_hardware(&file, CheckerLimits::default())
            .check()
            .unwrap();
        let imp = module.machines["A"].clone();
        let mut spc = imp.clone();
        let mut extra = spc.state_layout[0].clone();
        extra.offset = 4;
        extra.width = 1;
        spc.state_layout.push(extra);

        let mut c = Checker::new_hardware(&file, CheckerLimits::default());
        c.catalog_declarations().unwrap();
        c.resolve_type_aliases().unwrap();
        c.resolve_adts().unwrap();
        let abs = &module.models["wire"];
        assert!(c
            .analyze_abs(abs, (0, 0), &imp, &imp, &[false])
            .is_ok_and(|map| map == [0, 1, 2, 3]));
        let e = c
            .analyze_abs(abs, (0, 0), &imp, &spc, &[false])
            .unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0816);
        assert!(e.to_string().contains("a spec bit has no source"), "{e}");
    }
}
