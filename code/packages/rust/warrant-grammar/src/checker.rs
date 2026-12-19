//! # Warrant Type Checker and Semantic Analysis (VER04d / VER-P007)
//!
//! Enforces scope rules, namespace separation, forward-reference resolution,
//! acyclic model definitions, strict subtyping (Nat <: Int, Bytes<N> <: Bytes),
//! operator typing, exhaustive matches, contract admissibility, and stable diagnostics
//! (`W0201`, `W0202`, `W0203`, `W0301`, `W0401`, `W0602`).
//!
//! WX-D1 (VER04k sections 1.2, 2.4 and 2.11) adds, in v1 documents only: the
//! twelve sequence names reserved in [`V1_FUNCTIONS`], the typing of the seven
//! D1 forms (`typecheck_wxd_d1`, with the expected type threaded inward), the
//! W0202 "not yet implemented in this version" refusal of the five D2 names,
//! the [`MAX_LIST_LITERAL`] cap (W0602), and (security review, E20) the
//! [`MAX_IDENTIFIER_BYTES`] cap on every identifier (W0602).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use crate::bits::{self, BitsTy, MAX_BITS_INDEX, MAX_BITS_WIDTH};
use crate::fixed::FixedTy;
use crate::parser::{
    refuse_in_lane, AssumptionsDecl, BinaryOp, BoundDecl, Declaration, EnsuresDecl, Expression,
    FieldDecl, InputDecl, LabelsDecl, Lane, LaneRefusal, Literal, MachineDecl, MachineRow,
    MachineRowKind, MatchArm, ModelDecl, OpDecl, Parameter, Pattern, Profile, ProjKey,
    QualifiedName, RefinesDecl, RefinesRow, TypeExpr, UnaryOp, VectorsDecl, Version, WarrantFile,
    Width, MAX_PATTERN_DEPTH,
};
use crate::patterns::{self, PTy, Pat};

mod machine;
use machine::FtInfo;
pub use machine::{
    CheckedMachine, CheckedRefines, FlatLeaf, MachineLimits, MAX_FT_DEPTH, MAX_MACHINES,
    MAX_PATH_BYTES, MAX_REFINES_CLAIMS,
};

/// Most nodes the shape of a `match` scrutinee may expand to.
pub const MAX_SHAPE_NODES: usize = 4096;

/// Most arms one `match` may have (VER04j section 4.3).
pub const MAX_MATCH_ARMS: usize = 256;

/// Most rows one `vectors` table may declare (VER04j section 5.2: a tool-profile
/// constant; exhaustion is W0602).
pub const MAX_TABLE_ROWS: u64 = 100_000;

/// Most rows all the tables of one document may declare together.
pub const MAX_DOCUMENT_ROWS: u64 = 250_000;

/// Most `inout` parameters one operation may have (VER04k section 4.3, W0713).
pub const MAX_INOUT_PARAMS: usize = 4;

/// Most rows one `ensures` block may have (VER04k section 4.2, W0602).
pub const MAX_ENSURES_ROWS: usize = 32;

/// Names reserved in every document (VER04 section 2).
const V0_BUILTINS: [&str; 18] = [
    "Bool", "Int", "Nat", "U8", "U64", "Bytes", "List", "Option", "Result", "len", "at", "concat",
    "fixed", "div", "Some", "None", "Ok", "Err",
];

/// The six types WX-B adds; reserved only in v1 documents.
const V1_TYPES: [&str; 6] = ["U16", "U32", "I8", "I16", "I32", "I64"];

/// The v1 built-in *functions* (WX-B, WX-C, WX-H and WX-D).  Reserved, and in
/// scope, only in v1 documents (VER04j section 1.2, VER04k section 1.2): a v0
/// document may still define its own model called `rem`, `shl` or `take` and
/// keeps meaning that definition.
///
/// The last twelve are the WX-D sequence names.  All twelve are reserved from
/// slice D1 on, so that no v1 document written between D1 and D2 can claim
/// one of the D2 names for itself and then change meaning when D2 lands:
///
/// ```text
///   D1, implemented here      take drop slice replicate range to_list to_bytes
///   D2, reserved, refused     fold map count all any
///                             ("not yet implemented in this version", W0202)
/// ```
pub const V1_FUNCTIONS: [&str; 45] = [
    "widen",
    "wrap",
    "try",
    "to_int",
    "to_nat",
    "max_value",
    "min_value",
    "checked_add",
    "checked_sub",
    "checked_mul",
    "rem",
    "div_trunc",
    "rem_trunc",
    "unwrap_or",
    "bit_and",
    "bit_or",
    "bit_xor",
    "bit_not",
    "shl",
    "shr",
    "sar",
    "rotl",
    "rotr",
    "popcount",
    "clz",
    "ctz",
    "bit",
    "be_bytes",
    "le_bytes",
    "from_be",
    "from_le",
    "imin",
    "imax",
    // WX-D1 (VER04k section 2.2): typed below, evaluated by `codegen`.
    "take",
    "drop",
    "slice",
    "replicate",
    "range",
    "to_list",
    "to_bytes",
    // WX-D2: reserved now, implemented later.
    "fold",
    "map",
    "count",
    "all",
    "any",
];

/// The seven WX-D1 sequence built-ins this tool version implements.
const WXD_D1: [&str; 7] = [
    "take",
    "drop",
    "slice",
    "replicate",
    "range",
    "to_list",
    "to_bytes",
];

/// The five higher-order WX-D2 names: reserved in v1, not yet implemented.
const WXD_D2: [&str; 5] = ["fold", "map", "count", "all", "any"];

/// Most elements one list literal of a v1 document may have (VER04k section
/// 2.11, `MAX_LIST_LITERAL`).  Over it is W0602.  The cap is a *checker* rule
/// and applies only to v1 documents: a v0 document keeps its old behaviour,
/// where only the evaluator's 65,536-element guard applies.
///
/// Why a literal needs a cap at all when every sequence value is already
/// capped at 65,536 elements: a literal is source text that generated
/// evidence copies into Rust source and every lane's corpus, so its size is a
/// cost paid in every artifact, not once in one evaluation.
pub const MAX_LIST_LITERAL: usize = 4096;

/// Longest identifier of a v1 document, in bytes (VER04k section 9.1, E20).
/// Over it is W0602.  The same 128 bytes the binding parser allows a path
/// segment (VER04k section 6.2).  v0 documents keep their unbounded names.
pub const MAX_IDENTIFIER_BYTES: usize = 128;

/// The names the hardware profile adds (VER04w 3.5; `set` is VER04y 3.5), reserved **only** inside a
/// document that declares `profile hardware` (VER04w 3.6).  A pure v1 document may
/// keep using them as its own model names; `is_reserved_builtin` therefore does not
/// list them.
const HARDWARE_FUNCTIONS: [&str; 6] = ["bits", "to_bits", "extract", "zext", "sext", "set"];

/// W0811 for a bad written width or static argument (VER04w 4.2, "the one width
/// rule"), with a span on the offending expression.
fn bad_width(span: (usize, usize)) -> CheckerError {
    CheckerError {
        code: DiagnosticCode::W0811,
        kind: CheckerErrorKind::BitsRule(format!(
            "a Bits width must be an integer literal in 1..={MAX_BITS_WIDTH}"
        )),
        span,
    }
}

/// W0811 for an `extract` bound outside `0..=15` or not an integer literal.
fn bad_bound(span: (usize, usize)) -> CheckerError {
    CheckerError {
        code: DiagnosticCode::W0811,
        kind: CheckerErrorKind::BitsRule(format!(
            "an extract bound must be an integer literal in 0..={MAX_BITS_INDEX}"
        )),
        span,
    }
}

/// W0811 for a shift count or a bit index that is not an integer literal (v1 has no
/// constant folding, VER04w 3.5).
fn bad_count(what: &str, span: (usize, usize)) -> CheckerError {
    CheckerError {
        code: DiagnosticCode::W0811,
        kind: CheckerErrorKind::BitsRule(format!("a {what} must be an integer literal")),
        span,
    }
}

/// W0301 with a message of its own (a typing relation of VER04w 4.2, or an operator
/// of section 6).
fn bits_w0301(msg: impl Into<String>, span: (usize, usize)) -> CheckerError {
    CheckerError {
        code: DiagnosticCode::W0301,
        kind: CheckerErrorKind::BitsRule(msg.into()),
        span,
    }
}

/// The refusal messages of VER04w section 6, word for word.
const MSG_MUL: &str = "multiplication on Bits is not in the hardware profile";
const MSG_DIV: &str = "division on Bits is not in the hardware profile";
const MSG_SHIFT_BY_BITS: &str = "shift by a Bits amount is not in the hardware profile";
const MSG_NEG: &str = "negation on Bits is not in the hardware profile";

/// `<name> on Bits is not in the hardware profile` (`rotl`, `rotr`, `popcount`, ...).
fn excluded_on_bits(name: &str) -> String {
    format!("{name} on Bits is not in the hardware profile")
}

/// Is `name` a built-in reserved in a document of version `version`?
fn is_reserved_builtin(version: Version, name: &str) -> bool {
    V0_BUILTINS.contains(&name)
        || (version == Version::V1 && (V1_TYPES.contains(&name) || V1_FUNCTIONS.contains(&name)))
}

/// Defensive limits for semantic checking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckerLimits {
    pub max_work: usize,
    pub max_depth: usize,
}

impl Default for CheckerLimits {
    fn default() -> Self {
        Self {
            max_work: 1_000_000,
            max_depth: 64,
        }
    }
}

/// Closed diagnostic failure codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticCode {
    /// W0201: Duplicate symbol / test identity / contract declaration.
    W0201,
    /// W0202: Unbound or ambiguous name.
    W0202,
    /// W0203: Cyclic model / alias dependency or prohibited shadowing.
    W0203,
    /// W0301: Type, arity, width, constructor or match-exhaustiveness error.
    W0301,
    /// W0401: Missing or invalid input, bound, label or assumption contract.
    W0401,
    /// W0402: Hostile-input assumption, secrecy downgrade or ambiguous rejection.
    W0402,
    /// W0501: Invalid/missing export binding, constructor/observer or static instantiation.
    W0501,
    /// W0502: Failed binding negative control or fresh-output requirement.
    W0502,
    /// W0601: A vacuous contract: a `vectors` table whose `holds` calls no
    /// operation, or one with no rows (VER04j section 5.2).
    W0601,
    /// W0602: Incomplete mandatory solver/analyzer/observer evidence; budget exhaustion.
    W0602,
    /// W0710: Column/type mismatch of a `vectors` table: an unused column or a
    /// column type with no TFV decoding (VER04j section 5.4).
    W0710,
    /// W0713: A WX-G rule (VER04k section 1.4): an `inout` parameter whose
    /// post-state has no slot in the result type, an inadmissible `inout` type,
    /// more than four of them, `inout` on a `fresh` operation, or an `ensures`
    /// row that calls an operation or quantifies.
    W0713,
    /// W0711: A WX-F driver inconsistent with its operation (VER04k section
    /// 3.3, and 3.4 rule 5): wrong driven-parameter type, an unresolvable
    /// element path, an unconsumed parameter, a result mode the return type
    /// cannot carry, a fallible step on a non-`Result` operation, static
    /// parameters, proof obligations without `proofs_not_live=driver`, or a
    /// driver on a v0 document.
    W0711,
    /// W0701: A WX-F `faults=` entry that does not apply to the driver's
    /// shape (VER04k 3.4 rule 4).
    W0701,
    /// W0801: an invalid `profile` header clause (VER33 section 4.9): a profile
    /// name other than `algorithm`, a profile on a v0 document, a missing name.
    W0801,
    /// W0802: `measure` in an algorithm-profile document (ADL-001b is the item
    /// that will admit it; VER33 section 4.1).
    W0802,
    /// W0803: an unbounded loop or recursion in an algorithm-profile document.
    W0803,
    /// W0804: a float type in an algorithm-profile document (VER33 section 4.5).
    W0804,
    /// W0805: an effect or state construct in an algorithm-profile document
    /// (VER33 section 4.5: the profile is pure).
    W0805,
    /// W0806: an invalid `realizes` binding (VER33 section 4.8): an unknown
    /// embedding, a missing model function, or an arity or type mismatch
    /// between the op and the model function it realizes.
    W0806,
    /// W0807: an invalid `panic_messages` entry of a `realizes` binding
    /// (VER33 sections 4.8 and 8.2, R5): an empty or wildcard template, a
    /// duplicate, or a compiler-generated panic kind.
    W0807,
    /// W0808: a `Bits<..>` type in a document that is not `profile hardware`
    /// (VER04w 4.2).  The parser raises it for source text; the checker raises it
    /// for an AST relabelled to another profile (the backstop of slice 3).
    W0808,
    /// W0809: a `profile hardware` document reached an entry point that is not the
    /// hardware lane (VER04w section 9).  The full text is the sentence of 9.2.
    W0809,
    /// W0810: a construct or name the `hardware` profile does not admit
    /// (VER04w sections 3.6 and 4.3), found in the AST.
    W0810,
    /// W0811: a written width or static argument of the hardware profile that is
    /// outside its range or is not an integer literal (VER04w 4.2, "the one width
    /// rule"): `zext<17>`, `extract<16,0>`, `shl(a, n)`, `bit(a, i)`.
    W0811,
    /// W0814: a `machine` or `refines` declaration in a document that is not
    /// `profile machine`, or one of the two words used as a name inside one
    /// (VER04y section 2).
    W0814,
    /// W0815: a malformed `machine`: a missing or repeated row, a name of the
    /// wrong kind, a wrong signature (VER04y 4.3).
    W0815,
    /// W0816: a malformed `refines`: the row rules, the `abs` wiring rules and the
    /// completeness rules of VER04y 5.4.
    W0816,
    /// W0817: an aggregate that is not a hardware value (VER04y 3.2): a field outside
    /// `Bool` / `Bits<N>` / flat-able aggregates, nesting deeper than 4, a leaf-bit
    /// limit exceeded, or a canonical path over 256 bytes.
    W0817,
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::W0201 => write!(f, "W0201"),
            Self::W0202 => write!(f, "W0202"),
            Self::W0203 => write!(f, "W0203"),
            Self::W0301 => write!(f, "W0301"),
            Self::W0401 => write!(f, "W0401"),
            Self::W0402 => write!(f, "W0402"),
            Self::W0501 => write!(f, "W0501"),
            Self::W0502 => write!(f, "W0502"),
            Self::W0601 => write!(f, "W0601"),
            Self::W0602 => write!(f, "W0602"),
            Self::W0710 => write!(f, "W0710"),
            Self::W0713 => write!(f, "W0713"),
            Self::W0711 => write!(f, "W0711"),
            Self::W0701 => write!(f, "W0701"),
            Self::W0801 => write!(f, "W0801"),
            Self::W0802 => write!(f, "W0802"),
            Self::W0803 => write!(f, "W0803"),
            Self::W0804 => write!(f, "W0804"),
            Self::W0805 => write!(f, "W0805"),
            Self::W0806 => write!(f, "W0806"),
            Self::W0807 => write!(f, "W0807"),
            Self::W0808 => write!(f, "W0808"),
            Self::W0809 => write!(f, "W0809"),
            Self::W0810 => write!(f, "W0810"),
            Self::W0811 => write!(f, "W0811"),
            Self::W0814 => write!(f, "W0814"),
            Self::W0815 => write!(f, "W0815"),
            Self::W0816 => write!(f, "W0816"),
            Self::W0817 => write!(f, "W0817"),
        }
    }
}

/// Detailed error reason without leaking secret inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckerErrorKind {
    /// A construct the document's profile excludes (VER33 section 4); the
    /// string names the construct.  The code says which class (W0802..W0805).
    ProfileRefusal(String),
    /// An invalid `realizes` binding (VER33 section 4.8); the code is W0806 or
    /// W0807 and the string says why.
    InvalidRealization(String),
    DuplicateSymbol(String),
    DuplicateTestName(String),
    DuplicateParameter(String),
    DuplicateContract(String),
    UnboundName(String),
    UnboundType(String),
    UnboundConstructor(String),
    CyclicDependency(String),
    ShadowedBinding(String),
    TypeMismatch {
        expected: String,
        actual: String,
    },
    ArityMismatch {
        expected: usize,
        actual: usize,
    },
    IncompatibleBranches {
        then_type: String,
        else_type: String,
    },
    IncompatibleMatchArms,
    NonExhaustiveMatch,
    ModelCallsOperation(String),
    InvalidBoundExpression,
    InvalidContract(String),
    MissingContract(String),
    MissingBinding(String),
    UnknownBoundOperation(String),
    InvalidErrorNormalization(String),
    MissingNegativeControl(String),
    MissingFreshRequirement(String),
    WorkBudgetExceeded,
    DepthBudgetExceeded,
    ArithmeticOverflow(String),
    /// WX-A: an arm every value of which earlier arms already take.
    RedundantArm,
    /// WX-A: `t.i` / `r.f` names no component or field of the type.
    NoSuchField(String),
    /// WX-A: projection of a variant that is not a record (use `match`).
    ProjectNonRecord(String),
    /// WX-A: a nullary constructor written with parentheses, `C()`.
    NullaryWithParens(String),
    /// WX-A: a match with more than [`MAX_MATCH_ARMS`] arms.
    TooManyArms,
    /// WX-E: a table, or a document's tables together, declare more rows than the
    /// tool profile allows.
    TableRows {
        rows: u64,
        limit: u64,
    },
    /// WX-E: a table with `rows 0`, or whose `holds` calls no operation.
    VacuousTable(String),
    /// WX-E: a column the `holds` expression never mentions.
    UnusedColumn(String),
    /// WX-E: a column type that a TFV row cannot carry (a symbolic width).
    UndecodableColumn(String),
    /// WX-D: a reserved v1 built-in that this tool version does not implement
    /// yet (the five D2 names, VER04k section 8).  Carries the built-in's name.
    NotYetImplemented(String),
    /// WX-D: a v1 list literal with more than [`MAX_LIST_LITERAL`] elements.
    ListLiteralTooLong {
        len: usize,
        limit: usize,
    },
    /// E20: a v1 identifier longer than [`MAX_IDENTIFIER_BYTES`].  Carries
    /// the length, not the name, so the diagnostic stays small.
    IdentifierTooLong {
        len: usize,
        limit: usize,
    },
    /// WX-G: a rule of VER04k section 4.2 or 4.3 (W0713); the text says which.
    Postcondition(String),
    /// WX-G: an `ensures` block with more than [`MAX_ENSURES_ROWS`] rows.
    TooManyEnsuresRows {
        len: usize,
        limit: usize,
    },
    /// WX-F: a driver inconsistent with its operation (W0711); the text says
    /// which rule of VER04k 3.3 (or 3.4 rule 5) failed.
    DriverInconsistency(String),
    /// WX-F: a driver fault-set problem (W0502 missing, W0701 inapplicable,
    /// W0601 unexercised); the text says which rule of VER04k 3.4 rule 4 or
    /// 3.5 failed.
    DriverFaultSet(String),
    /// W0809 (VER04w 9.2): the document is `profile hardware` and this entry is not
    /// the hardware lane; carries the lane that refused.
    UnsupportedLane(Lane),
    /// W0809 for a document in a profile other than `hardware` that is gated the same
    /// way: today `profile machine` (VER04y 2), whose sentence names `machine`.
    UnsupportedLaneFor(Lane, Profile),
    /// A rule of the hardware profile that has its own message (VER04w 3.5, 4.2 and
    /// 6): the text is the whole message, for example `multiplication on Bits is not
    /// in the hardware profile`.  The code says which class: W0301 for a typing
    /// relation or an operator of section 6, W0811 for a bad width or static
    /// argument, W0808 for `Bits` outside the profile.
    BitsRule(String),
    /// A rule of the machine profile that has its own message (VER04y 3.2, 3.5, 4.3,
    /// 5.3 and 5.4): the text is the whole message.  The code says which: W0815 for a
    /// `machine`, W0816 for a `refines`, W0817 for an aggregate that is not a
    /// hardware value, W0602 for a document-size budget.
    MachineRule(String),
}

/// Semantic checking error with source span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckerError {
    pub code: DiagnosticCode,
    pub kind: CheckerErrorKind,
    pub span: (usize, usize),
}

impl fmt::Display for CheckerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            // Spelled out, because "unbound name" alone would send an author
            // looking for a missing declaration they are not allowed to write.
            CheckerErrorKind::NotYetImplemented(name) => write!(
                f,
                "{}: reserved built-in `{name}` is not yet implemented in this version",
                self.code
            ),
            CheckerErrorKind::IdentifierTooLong { len, limit } => write!(
                f,
                "{}: an identifier of {len} bytes is longer than the {limit} bytes a v1 document allows",
                self.code
            ),
            // The one diagnostic whose whole text a specification fixes (VER04w 9.2).
            CheckerErrorKind::UnsupportedLane(lane) => {
                write!(
                    f,
                    "{}",
                    LaneRefusal {
                        lane: *lane,
                        profile: Profile::Hardware
                    }
                )
            }
            CheckerErrorKind::UnsupportedLaneFor(lane, profile) => write!(
                f,
                "{}",
                LaneRefusal {
                    lane: *lane,
                    profile: *profile
                }
            ),
            // The messages of VER04w section 6 are fixed text: print them as such.
            CheckerErrorKind::BitsRule(msg) | CheckerErrorKind::MachineRule(msg) => {
                write!(f, "{}: {msg}", self.code)
            }
            kind => write!(f, "{}: {:?}", self.code, kind),
        }
    }
}

impl CheckerError {
    /// The W0809 refusal of `lane`, as a checker error (span `(0, 0)`: the gate
    /// reads the header, not a token).
    pub fn unsupported_lane(lane: Lane) -> Self {
        Self {
            code: DiagnosticCode::W0809,
            kind: CheckerErrorKind::UnsupportedLane(lane),
            span: (0, 0),
        }
    }
}

impl From<LaneRefusal> for CheckerError {
    fn from(r: LaneRefusal) -> Self {
        if r.profile == Profile::Hardware {
            Self::unsupported_lane(r.lane)
        } else {
            Self {
                code: DiagnosticCode::W0809,
                kind: CheckerErrorKind::UnsupportedLaneFor(r.lane, r.profile),
                span: (0, 0),
            }
        }
    }
}

impl std::error::Error for CheckerError {}

/// Semantic types supported in the Warrant pure v0 profile.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Bool,
    Int,
    Nat,
    U8,
    U64,
    /// The six fixed-width types added by WX-B (v1 documents only).
    U16,
    U32,
    I8,
    I16,
    I32,
    I64,
    Bytes,
    FixedBytes(u64),
    FixedBytesParam(String),
    List(Box<Type>),
    Option(Box<Type>),
    Result(Box<Type>, String), // String is declared error type name
    ErrorVariant(String),      // Specific nominal error variant
    /// WX-A: `(T1, ..., Tn)`, structural (VER04j section 4.2).
    Tuple(Vec<Type>),
    /// WX-A: a declared record or variant, nominal, by type name.
    Adt(String),
    /// VER04w: `Bits<N>`, `1 <= N <= 16` ([`crate::bits::MAX_BITS_WIDTH`]).  Only a
    /// `profile hardware` document can have one; the width is held as the checker
    /// received it (a `u32`, range-checked on its `u64` source first) and a
    /// [`crate::bits::BitsTy`] is rebuilt from it wherever a rule needs the type.
    Bits(u32),
}

impl Type {
    /// Format type representation for error messages.
    pub fn display_name(&self) -> String {
        match self {
            Self::Bool => "Bool".to_string(),
            Self::Int => "Int".to_string(),
            Self::Nat => "Nat".to_string(),
            Self::U8 => "U8".to_string(),
            Self::U64 => "U64".to_string(),
            Self::U16 => "U16".to_string(),
            Self::U32 => "U32".to_string(),
            Self::I8 => "I8".to_string(),
            Self::I16 => "I16".to_string(),
            Self::I32 => "I32".to_string(),
            Self::I64 => "I64".to_string(),
            Self::Bytes => "Bytes".to_string(),
            Self::FixedBytes(n) => format!("Bytes<{n}>"),
            Self::FixedBytesParam(p) => format!("Bytes<{p}>"),
            Self::List(inner) => format!("List<{}>", inner.display_name()),
            Self::Option(inner) => format!("Option<{}>", inner.display_name()),
            Self::Result(inner, err) => format!("Result<{}, {err}>", inner.display_name()),
            Self::ErrorVariant(v) => format!("ErrorVariant({v})"),
            Self::Tuple(ts) => {
                let items: Vec<String> = ts.iter().map(Type::display_name).collect();
                format!("({})", items.join(", "))
            }
            Self::Adt(n) => n.clone(),
            Self::Bits(n) => format!("Bits<{n}>"),
        }
    }

    /// The fixed-width type this semantic type denotes, if it is one of the
    /// eight (`U8`, `U64` and the six v1 additions).
    pub fn fixed(&self) -> Option<FixedTy> {
        Some(match self {
            Self::U8 => FixedTy::U8,
            Self::U16 => FixedTy::U16,
            Self::U32 => FixedTy::U32,
            Self::U64 => FixedTy::U64,
            Self::I8 => FixedTy::I8,
            Self::I16 => FixedTy::I16,
            Self::I32 => FixedTy::I32,
            Self::I64 => FixedTy::I64,
            // Wildcard audit (VER04w 14, slice 3): right for `Bits`.  A `Bits<N>` is
            // not one of the eight fixed-width integers (it has no signedness), so
            // `fixed()` is `None`; the `Bits` arms are separate, explicit code.
            _ => return None,
        })
    }

    /// The semantic type of a fixed-width type.
    pub fn from_fixed(ty: FixedTy) -> Type {
        match ty {
            FixedTy::U8 => Type::U8,
            FixedTy::U16 => Type::U16,
            FixedTy::U32 => Type::U32,
            FixedTy::U64 => Type::U64,
            FixedTy::I8 => Type::I8,
            FixedTy::I16 => Type::I16,
            FixedTy::I32 => Type::I32,
            FixedTy::I64 => Type::I64,
        }
    }

    /// Checks if a value of type `self` can be supplied where `target` is expected.
    /// Strict subtyping rules in v0:
    /// - Nat <: Int
    /// - Bytes<N> <: Bytes
    pub fn is_assignable_to(&self, target: &Type) -> bool {
        if self == target {
            return true;
        }
        match (self, target) {
            (Type::Nat, Type::Int) => true,
            (Type::FixedBytes(_), Type::Bytes) => true,
            (Type::FixedBytesParam(_), Type::Bytes) => true,
            (Type::List(a), Type::List(b)) => a == b,
            (Type::Option(a), Type::Option(b)) => a.is_assignable_to(b),
            (Type::Result(ok_a, err_a), Type::Result(ok_b, err_b)) => {
                err_a == err_b && ok_a.is_assignable_to(ok_b)
            }
            // Wildcard audit (VER04w 14, slice 3): right for `Bits`.  A `Bits<N>` is
            // assignable to exactly itself, which the `self == target` test above
            // already decided; there is no subtyping into or out of `Bits` (no
            // implicit conversion in either direction, VER04w 3.4).
            _ => false,
        }
    }

    /// Computes the least upper bound (common supertype) under widening.
    pub fn common_type(a: &Type, b: &Type) -> Option<Type> {
        if a == b {
            return Some(a.clone());
        }
        match (a, b) {
            (Type::Nat, Type::Int) | (Type::Int, Type::Nat) => Some(Type::Int),
            (Type::FixedBytes(_), Type::Bytes) | (Type::Bytes, Type::FixedBytes(_)) => {
                Some(Type::Bytes)
            }
            (Type::FixedBytesParam(_), Type::Bytes) | (Type::Bytes, Type::FixedBytesParam(_)) => {
                Some(Type::Bytes)
            }
            (Type::FixedBytes(_), Type::FixedBytes(_)) => Some(Type::Bytes),
            (Type::FixedBytesParam(_), Type::FixedBytesParam(_)) => Some(Type::Bytes),
            (Type::Option(inner_a), Type::Option(inner_b)) => {
                Self::common_type(inner_a, inner_b).map(|t| Type::Option(Box::new(t)))
            }
            (Type::Result(ok_a, err_a), Type::Result(ok_b, err_b)) if err_a == err_b => {
                Self::common_type(ok_a, ok_b).map(|t| Type::Result(Box::new(t), err_a.clone()))
            }
            // Wildcard audit (VER04w 14, slice 3): right for `Bits`.  Two `Bits` types
            // have a common type only when equal, which the `a == b` test above
            // already decided, so `if c then Bits<4> else Bits<5>` has none.
            _ => None,
        }
    }
}

/// Checked operation metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedOp {
    pub name: String,
    pub static_params: Vec<String>,
    pub params: Vec<(String, Type)>,
    pub return_type: Type,
    pub is_fresh: bool,
    pub span: (usize, usize),
}

/// Checked pure model metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedModel {
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub target_type: Type,
    pub body_type: Type,
    pub span: (usize, usize),
}

/// Checked error definition metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedError {
    pub name: String,
    pub variants: BTreeSet<String>,
    pub span: (usize, usize),
}

/// One constructor of a checked record or variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedCtor {
    pub name: String,
    pub fields: Vec<(String, Type)>,
}

/// A checked record (one constructor named like the type) or variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedAdt {
    pub name: String,
    pub is_record: bool,
    pub ctors: Vec<CheckedCtor>,
    pub span: (usize, usize),
}

/// Successfully checked Warrant module.
#[derive(Clone, PartialEq, Eq)]
pub struct CheckedWarrantModule {
    pub module_name: String,
    pub type_aliases: BTreeMap<String, Type>,
    pub errors: BTreeMap<String, CheckedError>,
    pub models: BTreeMap<String, CheckedModel>,
    pub operations: BTreeMap<String, CheckedOp>,
    pub examples: Vec<String>,
    pub claims: Vec<String>,
    /// VER04y 4: the checked `machine` declarations by name (empty outside
    /// `profile machine`).
    pub machines: BTreeMap<String, CheckedMachine>,
    /// VER04y 5: the checked `refines` claims by name (empty outside
    /// `profile machine`).
    pub refinements: BTreeMap<String, CheckedRefines>,
}

/// `Debug` prints the seven original fields always, and `machines` / `refinements` only when
/// non-empty.  The repository pins a hash of the `{:?}` text of the checked v0 documents
/// (`tests/v0_compat.rs`); a document with no `machine` prints exactly what it printed before
/// VER04y slice 3 added the two maps.
impl std::fmt::Debug for CheckedWarrantModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("CheckedWarrantModule");
        d.field("module_name", &self.module_name)
            .field("type_aliases", &self.type_aliases)
            .field("errors", &self.errors)
            .field("models", &self.models)
            .field("operations", &self.operations)
            .field("examples", &self.examples)
            .field("claims", &self.claims);
        if !self.machines.is_empty() {
            d.field("machines", &self.machines);
        }
        if !self.refinements.is_empty() {
            d.field("refinements", &self.refinements);
        }
        d.finish()
    }
}

/// A declared record or variant before its field types are resolved: whether it
/// is a record, its constructors with their field declarations, and its span.
type RawAdt<'a> = (bool, Vec<(String, Vec<&'a FieldDecl<'a>>)>, (usize, usize));

/// State tracking for semantic checking.
pub struct Checker<'a> {
    file: &'a WarrantFile<'a>,
    limits: CheckerLimits,
    /// Set at construction when the document is `profile hardware` and the entry is
    /// not the hardware lane; the first fallible call ([`Checker::check`]) returns it
    /// before doing any work (VER04w 9.1).  `Checker::new` stays infallible.
    refusal: Option<LaneRefusal>,
    work_count: usize,
    depth: usize,
    /// Shape nodes expanded for the current `match` (capped, see `pty_of`).
    shape_nodes: usize,

    // Module namespace symbols
    type_aliases: BTreeMap<String, TypeExpr<'a>>,
    resolved_aliases: BTreeMap<String, Type>,
    errors: BTreeMap<String, (BTreeSet<String>, (usize, usize))>,
    models: BTreeMap<String, &'a ModelDecl<'a>>,
    operations: BTreeMap<String, &'a OpDecl<'a>>,

    // WX-A: declared records and variants.  `adt_raw` is filled by the catalog
    // pass (names and unresolved field types), `adts` once the field types are
    // resolved (pass 2b), `ctor_index` maps a constructor name to
    // (type name, constructor index).
    adt_raw: BTreeMap<String, RawAdt<'a>>,
    adts: BTreeMap<String, CheckedAdt>,
    ctor_index: BTreeMap<String, (String, usize)>,

    // Test namespace symbols
    test_symbols: HashSet<String>,

    // WX-E: the document's tables, in declaration order.
    vectors: Vec<&'a VectorsDecl<'a>>,

    // Contracts
    labels: BTreeMap<String, &'a LabelsDecl<'a>>,
    bounds: BTreeMap<String, &'a BoundDecl<'a>>,
    inputs: BTreeMap<String, &'a InputDecl<'a>>,

    // WX-G: the `ensures` blocks by operation name, in declaration order of
    // first appearance.  Private to the checker: no field is added to
    // `CheckedWarrantModule` (VER04k section 1.3, item 3).
    ensures: BTreeMap<String, &'a EnsuresDecl<'a>>,

    // VER04y: the `machine` and `refines` declarations in source order, the limits
    // of section 9, and the memo of the flat-able-type measure (one entry per named
    // record, so a shared DAG of types costs linear work).
    machine_decls: Vec<&'a MachineDecl<'a>>,
    refines_decls: Vec<&'a RefinesDecl<'a>>,
    machine_names: HashSet<String>,
    machine_limits: MachineLimits,
    ft_memo: HashMap<String, FtInfo>,
}

impl<'a> Checker<'a> {
    /// The ordinary checker.  Infallible, as before; a `profile hardware` document
    /// is recorded as refused (lane `rust-check`) and [`Checker::check`] returns
    /// W0809 for it.
    pub fn new(file: &'a WarrantFile<'a>, limits: CheckerLimits) -> Self {
        let refusal = refuse_in_lane(file, Lane::RustCheck).err();
        Self::build(file, limits, refusal)
    }

    /// The hardware lane's checker: accepts a `profile hardware` document
    /// (VER04w 9.1).  Its only callers are [`check_hardware`] and the hardware tests.
    pub fn new_hardware(file: &'a WarrantFile<'a>, limits: CheckerLimits) -> Self {
        Self::build(file, limits, None)
    }

    fn build(
        file: &'a WarrantFile<'a>,
        limits: CheckerLimits,
        refusal: Option<LaneRefusal>,
    ) -> Self {
        Self {
            file,
            limits,
            refusal,
            work_count: 0,
            depth: limits.max_depth,
            shape_nodes: 0,
            type_aliases: BTreeMap::new(),
            resolved_aliases: BTreeMap::new(),
            errors: BTreeMap::new(),
            models: BTreeMap::new(),
            operations: BTreeMap::new(),
            adt_raw: BTreeMap::new(),
            adts: BTreeMap::new(),
            ctor_index: BTreeMap::new(),
            test_symbols: HashSet::new(),
            vectors: Vec::new(),
            labels: BTreeMap::new(),
            bounds: BTreeMap::new(),
            inputs: BTreeMap::new(),
            ensures: BTreeMap::new(),
            machine_decls: Vec::new(),
            refines_decls: Vec::new(),
            machine_names: HashSet::new(),
            machine_limits: MachineLimits::default(),
            ft_memo: HashMap::new(),
        }
    }

    /// Use these machine limits (VER04y section 9) in place of the defaults.  The
    /// limits are validated against their ceilings when the check starts: a value
    /// over its ceiling is W0602 and nothing else is read.
    pub fn with_machine_limits(mut self, limits: MachineLimits) -> Self {
        self.machine_limits = limits;
        self
    }

    fn charge_work(&mut self, span: (usize, usize)) -> Result<(), CheckerError> {
        self.work_count += 1;
        if self.work_count > self.limits.max_work {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::WorkBudgetExceeded,
                span,
            });
        }
        Ok(())
    }

    fn enter_scope<F, R>(&mut self, span: (usize, usize), f: F) -> Result<R, CheckerError>
    where
        F: FnOnce(&mut Self) -> Result<R, CheckerError>,
    {
        if self.depth == 0 {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::DepthBudgetExceeded,
                span,
            });
        }
        self.depth -= 1;
        let res = f(self);
        self.depth += 1;
        res
    }

    /// Primary entry point: perform all checking passes.
    pub fn check(mut self) -> Result<CheckedWarrantModule, CheckerError> {
        // The lane gate: first, before any pass reads the document.
        if let Some(refusal) = self.refusal {
            return Err(refusal.into());
        }
        // Pass 0a (algorithm profile): the profile is a restriction, so a
        // document that opts in is refused before anything else is resolved.
        // The guarded parser already refuses the words; this pass keeps the
        // checker honest for an AST built without it.
        if self.file.profile == Profile::Algorithm {
            check_algorithm_profile(self.file)?;
        }
        // Pass 0b (hardware profile, VER04w 2, 4.3 and 3.6): the same restriction
        // for an AST built without the parser.
        if self.file.profile.is_hardware_family() {
            // A profile requires `v1` (VER04w 2; the parser's rule, W0801 "a profile on
            // a v0 document").  `version` and `profile` are public fields, so a hand-built
            // `Version::V0` hardware document would otherwise check: its v0 rules (for
            // instance the v0 `match` and the legacy fixed-width literals) are not the
            // ones section 3.5 was written against.
            //
            //   warrant t v1 profile hardware     parses, checks
            //   file.version = Version::V0        W0801 here, before any pass reads a body
            if self.file.version != Version::V1 {
                return Err(CheckerError {
                    code: DiagnosticCode::W0801,
                    kind: CheckerErrorKind::ProfileRefusal(
                        "a profile requires a `v1` document".to_string(),
                    ),
                    span: self.file.span,
                });
            }
            // VER04y 9: a limit above its ceiling is refused before anything is read,
            // so before the declaration walk too.
            self.machine_limits.validate()?;
            check_hardware_profile(self.file)?;
        }

        // Pass 0 (v1 only, E20): no identifier longer than 128 bytes.
        if self.file.version == Version::V1 {
            check_identifier_lengths(self.file)?;
        }

        // Pass 1: Catalog declarations into namespaces and detect duplicates
        self.catalog_declarations()?;

        // Pass 2: Resolve type aliases and detect cycles among types
        self.resolve_type_aliases()?;

        // Pass 2b (WX-A): resolve record/variant field types, reject cycles
        self.resolve_adts()?;

        // Pass 3: Validate model function dependencies (must be acyclic and not call operations)
        self.validate_model_dependencies()?;

        // Pass 4: Validate operations (parameters, refinements)
        let checked_ops = self.validate_operations()?;

        // Pass 5: Type-check model function bodies
        let checked_models = self.typecheck_models()?;

        // Pass 5b (VER04y 3 to 5): the `machine` and `refines` declarations, once every
        // model signature is known.  Types and names only: no model body is evaluated.
        let (machines, refinements) = self.check_machines(&checked_models)?;

        // Pass 6: Type-check examples and claims
        self.typecheck_examples_and_claims()?;

        // Pass 6b (WX-G): the `ensures` blocks.
        self.typecheck_ensures(&checked_ops)?;

        // Pass 7: Check contracts (labels, bounds, inputs, assumptions)
        self.check_contracts()?;

        // Construct CheckedWarrantModule
        let mut checked_errors = BTreeMap::new();
        for (name, (variants, span)) in &self.errors {
            checked_errors.insert(
                name.clone(),
                CheckedError {
                    name: name.clone(),
                    variants: variants.clone(),
                    span: *span,
                },
            );
        }

        let mut examples = Vec::new();
        let mut claims = Vec::new();
        for decl in &self.file.declarations {
            match decl {
                Declaration::Example(e) => examples.push(e.name.to_string()),
                Declaration::Claim(c) => claims.push(c.name.to_string()),
                _ => {}
            }
        }

        Ok(CheckedWarrantModule {
            module_name: self.file.name.to_string(),
            type_aliases: self.resolved_aliases,
            errors: checked_errors,
            models: checked_models,
            operations: checked_ops,
            examples,
            claims,
            machines,
            refinements,
        })
    }

    // ── Pass 1: Catalog Declarations ────────────────────────────────────────

    fn catalog_declarations(&mut self) -> Result<(), CheckerError> {
        let mut module_symbols = HashSet::new();
        let mut seen_assumptions = HashSet::new();

        // Built-in types and callables reserved in module symbol namespace
        // (the v1 names only in a v1 document, VER04j section 1.2).
        for b in V0_BUILTINS {
            module_symbols.insert(b.to_string());
        }
        if self.file.version == Version::V1 {
            for b in V1_TYPES.iter().chain(V1_FUNCTIONS.iter()) {
                module_symbols.insert((*b).to_string());
            }
        }

        for decl in &self.file.declarations {
            self.charge_work((0, 0))?;
            match decl {
                Declaration::Model(m) => {
                    if !module_symbols.insert(m.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(m.name.to_string()),
                            span: m.span,
                        });
                    }
                    if m.body.is_none() {
                        // Type alias: model Name = type
                        self.type_aliases
                            .insert(m.name.to_string(), m.target_type.clone());
                    } else {
                        // Pure model function: model Name(...) -> ... = expr
                        self.models.insert(m.name.to_string(), m);
                    }
                }
                Declaration::Error(e) => {
                    if !module_symbols.insert(e.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(e.name.to_string()),
                            span: e.span,
                        });
                    }
                    let mut variants = BTreeSet::new();
                    for v in &e.variants {
                        if !variants.insert(v.to_string()) {
                            return Err(CheckerError {
                                code: DiagnosticCode::W0201,
                                kind: CheckerErrorKind::DuplicateSymbol(format!(
                                    "{}.{}",
                                    e.name, v
                                )),
                                span: e.span,
                            });
                        }
                    }
                    self.errors.insert(e.name.to_string(), (variants, e.span));
                }
                Declaration::Op(op) => {
                    if !module_symbols.insert(op.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(op.name.to_string()),
                            span: op.span,
                        });
                    }
                    self.operations.insert(op.name.to_string(), op);
                }
                Declaration::Record(r) => {
                    if !module_symbols.insert(r.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(r.name.to_string()),
                            span: r.span,
                        });
                    }
                    // A record's name is both its type and its one constructor.
                    self.ctor_index
                        .insert(r.name.to_string(), (r.name.to_string(), 0));
                    self.adt_raw.insert(
                        r.name.to_string(),
                        (
                            true,
                            vec![(r.name.to_string(), r.fields.iter().collect())],
                            r.span,
                        ),
                    );
                }
                Declaration::Variant(v) => {
                    if !module_symbols.insert(v.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(v.name.to_string()),
                            span: v.span,
                        });
                    }
                    let mut ctors = Vec::new();
                    for (i, c) in v.ctors.iter().enumerate() {
                        if !module_symbols.insert(c.name.to_string()) {
                            return Err(CheckerError {
                                code: DiagnosticCode::W0201,
                                kind: CheckerErrorKind::DuplicateSymbol(c.name.to_string()),
                                span: c.span,
                            });
                        }
                        self.ctor_index
                            .insert(c.name.to_string(), (v.name.to_string(), i));
                        ctors.push((c.name.to_string(), c.fields.iter().collect()));
                    }
                    self.adt_raw
                        .insert(v.name.to_string(), (false, ctors, v.span));
                }
                Declaration::Example(ex) => {
                    if !self.test_symbols.insert(ex.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateTestName(ex.name.to_string()),
                            span: ex.span,
                        });
                    }
                }
                Declaration::Claim(cl) => {
                    if !self.test_symbols.insert(cl.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateTestName(cl.name.to_string()),
                            span: cl.span,
                        });
                    }
                }
                // WX-E: a table shares the test-name namespace (section 5.2).
                Declaration::Vectors(v) => {
                    if !self.test_symbols.insert(v.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateTestName(v.name.to_string()),
                            span: v.span,
                        });
                    }
                    self.vectors.push(v);
                }
                // VER04y: reached only by a document that is not `profile machine`
                // (a hardware-family document is refused by `check_hardware_profile`
                // first), so the declaration is out of its profile.
                Declaration::Machine(d) => {
                    if self.file.profile != Profile::Machine {
                        return Err(machine_decl_refusal(d.span));
                    }
                    // VER04y 4.3: a machine shares the module namespace with models,
                    // records and types (W0201), and a document holds at most 64.
                    // `Bits` is a type name too (VER04w 3.1), though it is not in the
                    // built-in list.
                    if d.name == "Bits" || !module_symbols.insert(d.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(d.name.to_string()),
                            span: d.span,
                        });
                    }
                    if self.machine_decls.len() >= MAX_MACHINES {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0602,
                            kind: CheckerErrorKind::MachineRule(format!(
                                "more than {MAX_MACHINES} machines in one document"
                            )),
                            span: d.span,
                        });
                    }
                    self.machine_names.insert(d.name.to_string());
                    self.machine_decls.push(d);
                }
                Declaration::Refines(d) => {
                    if self.file.profile != Profile::Machine {
                        return Err(machine_decl_refusal(d.span));
                    }
                    // A claim may not share its name with a machine, model or type
                    // (VER04y 5.4); its name also joins the module namespace so a later
                    // declaration of the same name is refused too.
                    if !module_symbols.insert(d.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateSymbol(d.name.to_string()),
                            span: d.span,
                        });
                    }
                    // A claim shares the test-name namespace (a published claim name).
                    if !self.test_symbols.insert(d.name.to_string()) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateTestName(d.name.to_string()),
                            span: d.span,
                        });
                    }
                    if self.refines_decls.len() >= MAX_REFINES_CLAIMS {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0602,
                            kind: CheckerErrorKind::MachineRule(format!(
                                "more than {MAX_REFINES_CLAIMS} refines claims in one document"
                            )),
                            span: d.span,
                        });
                    }
                    self.refines_decls.push(d);
                }
                // WX-G: one `ensures` block per operation (W0201); that the
                // operation exists is checked once every operation is known.
                Declaration::Ensures(en) => {
                    if self.ensures.insert(en.op.to_string(), en).is_some() {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateContract(format!("ensures {}", en.op)),
                            span: en.span,
                        });
                    }
                }
                Declaration::Labels(lbl) => {
                    if self.labels.insert(lbl.name.to_string(), lbl).is_some() {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateContract(format!(
                                "labels {}",
                                lbl.name
                            )),
                            span: lbl.span,
                        });
                    }
                }
                Declaration::Bound(bnd) => {
                    if self.bounds.insert(bnd.name.to_string(), bnd).is_some() {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateContract(format!(
                                "bound {}",
                                bnd.name
                            )),
                            span: bnd.span,
                        });
                    }
                }
                Declaration::Input(inp) => {
                    let target_name = inp.target.segments.join(".");
                    if self.inputs.insert(target_name.clone(), inp).is_some() {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateContract(format!(
                                "input {target_name}"
                            )),
                            span: inp.span,
                        });
                    }
                }
                Declaration::Assumptions(a) => {
                    let (kind, span) = match a {
                        AssumptionsDecl::Platform { span, .. } => ("platform", *span),
                        AssumptionsDecl::Environment { span, .. } => ("environment", *span),
                    };
                    if !seen_assumptions.insert(kind) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0201,
                            kind: CheckerErrorKind::DuplicateContract(format!("assume {kind}")),
                            span,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    // ── Pass 2: Type Alias Resolution and Cycle Detection ──────────────────

    fn resolve_type_aliases(&mut self) -> Result<(), CheckerError> {
        let alias_names: Vec<String> = self.type_aliases.keys().cloned().collect();

        // Detect dependency cycles among aliases using DFS
        for name in &alias_names {
            let mut visited = Vec::new();
            self.check_alias_cycle(name, &mut visited)?;
        }

        // Topologically resolve all aliases
        for name in &alias_names {
            let raw_type = self.type_aliases.get(name).unwrap().clone();
            let resolved = self.resolve_type(&raw_type, &[])?;
            self.resolved_aliases.insert(name.clone(), resolved);
        }

        Ok(())
    }

    fn check_alias_cycle(
        &mut self,
        current: &str,
        path: &mut Vec<String>,
    ) -> Result<(), CheckerError> {
        self.charge_work((0, 0))?;
        if let Some(pos) = path.iter().position(|x| x == current) {
            let cycle = path[pos..].join(" -> ") + " -> " + current;
            return Err(CheckerError {
                code: DiagnosticCode::W0203,
                kind: CheckerErrorKind::CyclicDependency(cycle),
                span: (0, 0),
            });
        }

        if let Some(ty_expr) = self.type_aliases.get(current).cloned() {
            path.push(current.to_string());
            let deps = self.collect_type_dependencies(&ty_expr);
            for dep in deps {
                if self.type_aliases.contains_key(&dep) {
                    self.enter_scope((0, 0), |this| this.check_alias_cycle(&dep, path))?;
                }
            }
            path.pop();
        }
        Ok(())
    }

    fn collect_type_dependencies(&self, ty: &TypeExpr<'a>) -> Vec<String> {
        let mut deps = Vec::new();
        match ty {
            TypeExpr::Named { name, .. } => deps.push((*name).to_string()),
            TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => {
                deps.extend(self.collect_type_dependencies(inner));
            }
            TypeExpr::Result {
                ok_type, err_name, ..
            } => {
                deps.extend(self.collect_type_dependencies(ok_type));
                deps.push((*err_name).to_string());
            }
            TypeExpr::Tuple { elems, .. } => {
                for e in elems {
                    deps.extend(self.collect_type_dependencies(e));
                }
            }
            TypeExpr::Bytes { .. } | TypeExpr::Bits { .. } => {}
        }
        deps
    }

    fn resolve_type(
        &mut self,
        ty: &TypeExpr<'a>,
        static_params: &[String],
    ) -> Result<Type, CheckerError> {
        let span = type_expr_span(ty);
        self.charge_work(span)?;
        self.enter_scope(span, |this| match ty {
            TypeExpr::Named { name, span } => match *name {
                "Bool" => Ok(Type::Bool),
                "Int" => Ok(Type::Int),
                "Nat" => Ok(Type::Nat),
                "U8" => Ok(Type::U8),
                "U64" => Ok(Type::U64),
                "Bytes" => Ok(Type::Bytes),
                // WX-B types exist only in a v1 document; in v0 they fall
                // through to the alias lookup and are unbound names (W0202).
                other
                    if this.file.version == Version::V1 && FixedTy::from_name(other).is_some() =>
                {
                    Ok(Type::from_fixed(FixedTy::from_name(other).unwrap()))
                }
                other => {
                    if let Some(resolved) = this.resolved_aliases.get(other) {
                        return Ok(resolved.clone());
                    }
                    if let Some(raw) = this.type_aliases.get(other).cloned() {
                        return this.resolve_type(&raw, static_params);
                    }
                    if this.errors.contains_key(other) {
                        return Ok(Type::ErrorVariant(other.to_string()));
                    }
                    if this.adt_raw.contains_key(other) {
                        return Ok(Type::Adt(other.to_string()));
                    }
                    Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundType(other.to_string()),
                        span: *span,
                    })
                }
            },
            TypeExpr::Bytes { width, span } => match width {
                None => Ok(Type::Bytes),
                Some(Width::Literal(n)) => Ok(Type::FixedBytes(*n)),
                Some(Width::Named(param)) => {
                    if static_params.contains(&param.to_string()) {
                        Ok(Type::FixedBytesParam(param.to_string()))
                    } else {
                        Err(CheckerError {
                            code: DiagnosticCode::W0202,
                            kind: CheckerErrorKind::UnboundName(param.to_string()),
                            span: *span,
                        })
                    }
                }
            },
            // VER04w 3.2 and 4.2.  Two guards, because the AST is public:
            //   1. the profile gate comes first (W0808): a hardware AST relabelled to
            //      `Profile::Pure` (the `profile` field is public) must not check
            //      through an ordinary entry, so `Bits` without the profile is refused
            //      here exactly as the parser refuses it;
            //   2. the width is range-checked again (W0811): the parser has done so,
            //      but a hand-built `TypeExpr::Bits { width: 99, .. }` has not.
            TypeExpr::Bits { width, span } => {
                if !this.file.profile.is_hardware_family() {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0808,
                        kind: CheckerErrorKind::BitsRule(
                            "a hardware construct needs `profile hardware` in the header"
                                .to_string(),
                        ),
                        span: *span,
                    });
                }
                match BitsTy::from_written(u64::from(*width)) {
                    Some(t) => Ok(Type::Bits(t.width())),
                    None => Err(bad_width(*span)),
                }
            }
            TypeExpr::Tuple { elems, .. } => {
                let mut ts = Vec::with_capacity(elems.len());
                for e in elems {
                    ts.push(this.resolve_type(e, static_params)?);
                }
                Ok(Type::Tuple(ts))
            }
            TypeExpr::List { inner, .. } => {
                let inner_ty = this.resolve_type(inner, static_params)?;
                Ok(Type::List(Box::new(inner_ty)))
            }
            TypeExpr::Option { inner, .. } => {
                let inner_ty = this.resolve_type(inner, static_params)?;
                Ok(Type::Option(Box::new(inner_ty)))
            }
            TypeExpr::Result {
                ok_type,
                err_name,
                span,
            } => {
                let ok_ty = this.resolve_type(ok_type, static_params)?;
                if !this.errors.contains_key(*err_name) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundType((*err_name).to_string()),
                        span: *span,
                    });
                }
                Ok(Type::Result(Box::new(ok_ty), (*err_name).to_string()))
            }
        })
    }

    // ── Pass 2b (WX-A): records and variants ───────────────────────────────

    /// Resolve every field type, then require the "type mentions type"
    /// relation to be acyclic through tuples, records, variants, `List`,
    /// `Option`, `Result` and aliases (VER04j section 4.2): a cycle is W0203.
    /// Recursion would make a domain infinite and evaluation partial.
    fn resolve_adts(&mut self) -> Result<(), CheckerError> {
        let names: Vec<String> = self.adt_raw.keys().cloned().collect();
        for name in &names {
            let (is_record, ctors, span) = self.adt_raw[name].clone();
            let mut checked = Vec::new();
            for (cname, fields) in ctors {
                let mut fs = Vec::new();
                for f in fields {
                    let ty = self.resolve_type(&f.ty, &[])?;
                    if matches!(ty, Type::ErrorVariant(_)) {
                        // Error types are payload-free and finite; they are not
                        // value types (VER04j section 4.2).
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "a value type".to_string(),
                                actual: ty.display_name(),
                            },
                            span: f.span,
                        });
                    }
                    fs.push((f.name.to_string(), ty));
                }
                checked.push(CheckedCtor {
                    name: cname,
                    fields: fs,
                });
            }
            self.adts.insert(
                name.clone(),
                CheckedAdt {
                    name: name.clone(),
                    is_record,
                    ctors: checked,
                    span,
                },
            );
        }
        let mut done = HashSet::new();
        for name in &names {
            let mut path = Vec::new();
            self.check_adt_cycle(name, &mut path, &mut done)?;
        }
        Ok(())
    }

    /// Depth-first search for a cycle in the mention graph; a type whose whole
    /// subtree is cycle-free is remembered in `done` so a diamond of records
    /// (each mentioning the previous one twice) costs linear, not exponential,
    /// work.
    fn check_adt_cycle(
        &mut self,
        current: &str,
        path: &mut Vec<String>,
        done: &mut HashSet<String>,
    ) -> Result<(), CheckerError> {
        self.charge_work((0, 0))?;
        if done.contains(current) {
            return Ok(());
        }
        if let Some(pos) = path.iter().position(|x| x == current) {
            let cycle = path[pos..].join(" -> ") + " -> " + current;
            let span = self.adts.get(current).map(|a| a.span).unwrap_or((0, 0));
            return Err(CheckerError {
                code: DiagnosticCode::W0203,
                kind: CheckerErrorKind::CyclicDependency(cycle),
                span,
            });
        }
        let mut mentioned = Vec::new();
        if let Some(adt) = self.adts.get(current) {
            for c in &adt.ctors {
                for (_, t) in &c.fields {
                    Self::collect_adts(t, &mut mentioned);
                }
            }
        }
        path.push(current.to_string());
        for m in mentioned {
            self.enter_scope((0, 0), |this| this.check_adt_cycle(&m, path, done))?;
        }
        path.pop();
        done.insert(current.to_string());
        Ok(())
    }

    fn collect_adts(t: &Type, out: &mut Vec<String>) {
        match t {
            Type::Adt(n) => out.push(n.clone()),
            Type::Tuple(ts) => ts.iter().for_each(|t| Self::collect_adts(t, out)),
            Type::List(i) | Type::Option(i) | Type::Result(i, _) => Self::collect_adts(i, out),
            Type::Bool
            | Type::Int
            | Type::Nat
            | Type::U8
            | Type::U64
            | Type::U16
            | Type::U32
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::Bits(_)
            | Type::Bytes
            | Type::FixedBytes(_)
            | Type::FixedBytesParam(_)
            | Type::ErrorVariant(_) => {}
        }
    }

    /// A binder (parameter or quantifier binder; pattern variables and table
    /// columns go through [`Self::check_arm_binder`]) may not spell a
    /// constructor (VER04j section 4.2), nor, in a v1 document, a reserved
    /// built-in (VER04k section 1.2): W0203 either way.
    ///
    /// The built-in half closes a checker/evaluator split.  The checker reads
    /// an *applied* name, `take(..)`, as the built-in and never as a binder,
    /// so with a parameter called `take` the body `take(take, 0)` was typed
    /// as the built-in's `List<U8>` while the evaluator returned the
    /// parameter, and `model exp(range: Bool) -> List<Nat> = range(5)` was
    /// typed `List<Nat>` and evaluated to `Bool(true)`.  Refusing the binder
    /// removes the ambiguity for every reserved v1 name, the older WX-B/C/H
    /// built-ins and the v0 ones included.  A v0 binder may still spell any
    /// v1 name, which is an ordinary identifier there.
    fn check_binder_name(&self, name: &str, span: (usize, usize)) -> Result<(), CheckerError> {
        if self.ctor_index.contains_key(name)
            || (self.file.version == Version::V1 && is_reserved_builtin(Version::V1, name))
        {
            return Err(CheckerError {
                code: DiagnosticCode::W0203,
                kind: CheckerErrorKind::ShadowedBinding(name.to_string()),
                span,
            });
        }
        Ok(())
    }

    // ── Pass 3: Model Dependencies and Acyclic Validation ──────────────────

    fn validate_model_dependencies(&mut self) -> Result<(), CheckerError> {
        let model_names: Vec<String> = self.models.keys().cloned().collect();

        // Build call graph for model functions
        let mut call_graph: HashMap<String, HashSet<String>> = HashMap::new();
        let model_entries: Vec<(String, Option<Expression<'a>>, (usize, usize))> = self
            .models
            .iter()
            .map(|(k, v)| (k.clone(), v.body.clone(), v.span))
            .collect();

        for (name, body_opt, span) in model_entries {
            let mut calls = HashSet::new();
            if let Some(body) = &body_opt {
                self.collect_function_calls(body, &mut calls)?;
            }
            // Check if any model calls an operation (strictly forbidden in pure models!)
            for called in &calls {
                if self.operations.contains_key(called) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ModelCallsOperation(called.clone()),
                        span,
                    });
                }
            }
            call_graph.insert(name, calls);
        }

        // Detect recursion or mutual recursion in model functions
        for name in &model_names {
            let mut visited = Vec::new();
            self.check_model_cycle(name, &call_graph, &mut visited)?;
        }

        Ok(())
    }

    fn collect_function_calls(
        &mut self,
        expr: &Expression<'a>,
        calls: &mut HashSet<String>,
    ) -> Result<(), CheckerError> {
        let span = body_span(expr);
        self.charge_work(span)?;
        self.enter_scope(span, |this| {
            match expr {
                Expression::Reference { name, args, .. } => {
                    if args.is_some() && name.segments.len() == 1 {
                        calls.insert(name.segments[0].to_string());
                    }
                    if let Some(args_list) = args {
                        for arg in args_list {
                            this.collect_function_calls(arg, calls)?;
                        }
                    }
                }
                Expression::Binary { left, right, .. } => {
                    this.collect_function_calls(left, calls)?;
                    this.collect_function_calls(right, calls)?;
                }
                Expression::Unary { operand, .. } | Expression::Grouped { inner: operand, .. } => {
                    this.collect_function_calls(operand, calls)?;
                }
                Expression::Conditional {
                    condition,
                    then_branch,
                    else_branch,
                    ..
                } => {
                    this.collect_function_calls(condition, calls)?;
                    this.collect_function_calls(then_branch, calls)?;
                    this.collect_function_calls(else_branch, calls)?;
                }
                Expression::Match { target, arms, .. } => {
                    this.collect_function_calls(target, calls)?;
                    for arm in arms {
                        this.collect_function_calls(&arm.body, calls)?;
                    }
                }
                Expression::Quantified { body, .. } => {
                    this.collect_function_calls(body, calls)?;
                }
                Expression::List { elements, .. } => {
                    for el in elements {
                        this.collect_function_calls(el, calls)?;
                    }
                }
                Expression::Tuple { elements, .. } => {
                    for el in elements {
                        this.collect_function_calls(el, calls)?;
                    }
                }
                Expression::Project { base, .. } => {
                    this.collect_function_calls(base, calls)?;
                }
                Expression::Literal { .. } => {}
            }
            Ok(())
        })
    }

    fn check_model_cycle(
        &mut self,
        current: &str,
        graph: &HashMap<String, HashSet<String>>,
        path: &mut Vec<String>,
    ) -> Result<(), CheckerError> {
        self.charge_work((0, 0))?;
        if let Some(pos) = path.iter().position(|x| x == current) {
            let cycle = path[pos..].join(" -> ") + " -> " + current;
            return Err(CheckerError {
                code: DiagnosticCode::W0203,
                kind: CheckerErrorKind::CyclicDependency(cycle),
                span: (0, 0),
            });
        }

        if let Some(neighbors) = graph.get(current) {
            path.push(current.to_string());
            for next in neighbors {
                if self.models.contains_key(next) {
                    self.enter_scope((0, 0), |this| this.check_model_cycle(next, graph, path))?;
                }
            }
            path.pop();
        }
        Ok(())
    }

    // ── Pass 4: Validate Operations ────────────────────────────────────────

    fn validate_operations(&mut self) -> Result<BTreeMap<String, CheckedOp>, CheckerError> {
        let mut checked_ops = BTreeMap::new();
        let op_decls: Vec<OpDecl<'a>> = self.operations.values().map(|op| (*op).clone()).collect();

        for op in op_decls {
            let mut static_params = Vec::new();
            for sp in &op.static_params {
                static_params.push(sp.name.to_string());
            }
            let mut params = Vec::new();
            let mut env = HashMap::new();
            for p in &op.params {
                if env.contains_key(p.name) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0201,
                        kind: CheckerErrorKind::DuplicateParameter(p.name.to_string()),
                        span: p.span,
                    });
                }
                self.check_binder_name(p.name, p.span)?;
                let ty = self.resolve_type(&p.param_type, &static_params)?;
                env.insert(p.name.to_string(), ty.clone());
                params.push((p.name.to_string(), ty));
            }
            for p in &op.params {
                if let Some(refinement) = &p.refinement {
                    let ref_ty =
                        self.typecheck_expression(refinement, &env, Some(&Type::Bool), false)?;
                    if ref_ty != Type::Bool {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bool".to_string(),
                                actual: ref_ty.display_name(),
                            },
                            span: body_span(refinement),
                        });
                    }
                }
            }
            let return_type = self.resolve_type(&op.return_type, &static_params)?;
            self.check_inout(&op, &params, &return_type)?;
            checked_ops.insert(
                op.name.to_string(),
                CheckedOp {
                    name: op.name.to_string(),
                    static_params,
                    params,
                    return_type,
                    is_fresh: op.is_fresh,
                    span: op.span,
                },
            );
        }
        Ok(checked_ops)
    }

    // ── WX-G: `inout` parameters and `ensures` blocks (VER04k section 4) ───

    /// Is `ty` one a host mutable reference can pass and read back (VER04k
    /// section 4.3)?  `Bool`, the fixed-width integers, `Nat`, `Bytes`,
    /// `Bytes<N>` with a literal `N`, `List<T>` of one of those or of an
    /// admissible record, and records whose fields are all admissible.  A tuple
    /// (as the type or as a record field), an `Option`, a `Result`, a variant,
    /// an `Int` and a symbolic width are not.
    fn inout_admissible(&self, ty: &Type, in_list: bool, depth: usize) -> bool {
        if depth > 8 {
            return false;
        }
        match ty {
            Type::Bool | Type::Nat | Type::Bytes | Type::FixedBytes(_) => true,
            t if t.fixed().is_some() => true,
            Type::List(inner) => !in_list && self.inout_admissible(inner, true, depth + 1),
            Type::Adt(name) => self.adts.get(name).is_some_and(|a| {
                a.is_record
                    && a.ctors.iter().all(|c| {
                        c.fields
                            .iter()
                            .all(|(_, f)| self.inout_admissible(f, false, depth + 1))
                    })
            }),
            Type::Int
            | Type::U8
            | Type::U64
            | Type::U16
            | Type::U32
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::Bits(_)
            | Type::FixedBytesParam(_)
            | Type::Option(_)
            | Type::Result(..)
            | Type::ErrorVariant(_)
            | Type::Tuple(_) => false,
        }
    }

    /// The `inout` rules of one operation: at most four, runtime parameters of an
    /// admissible type, not on a `fresh` operation, and a post-state slot in the
    /// result type (S1 to S4).  Every refusal is W0713.
    fn check_inout(
        &self,
        op: &OpDecl<'a>,
        params: &[(String, Type)],
        return_type: &Type,
    ) -> Result<(), CheckerError> {
        let inout: Vec<(&crate::parser::Parameter<'a>, &Type)> = op
            .params
            .iter()
            .zip(params.iter().map(|(_, t)| t))
            .filter(|(p, _)| p.inout)
            .collect();
        if inout.is_empty() {
            return Ok(());
        }
        let refuse = |span: (usize, usize), msg: String| CheckerError {
            code: DiagnosticCode::W0713,
            kind: CheckerErrorKind::Postcondition(msg),
            span,
        };
        if inout.len() > MAX_INOUT_PARAMS {
            return Err(refuse(
                op.span,
                format!(
                    "operation `{}` has {} inout parameters; at most {MAX_INOUT_PARAMS} are allowed",
                    op.name,
                    inout.len()
                ),
            ));
        }
        if op.is_fresh {
            return Err(refuse(
                op.span,
                format!(
                    "operation `{}` is `fresh` and has an inout parameter: a post-state is the caller's own buffer",
                    op.name
                ),
            ));
        }
        for (p, ty) in &inout {
            if !self.inout_admissible(ty, false, 0) {
                return Err(refuse(
                    p.span,
                    format!(
                        "inout parameter `{}` has type {}, which a host mutable reference cannot carry",
                        p.name,
                        ty.display_name()
                    ),
                ));
            }
        }
        let posts: Vec<Type> = inout.iter().map(|(_, t)| (*t).clone()).collect();
        if resolve_post_slot(&posts, &slot_shape(return_type)).is_none() {
            return Err(refuse(
                op.span,
                format!(
                    "the result type {} of `{}` has no post-state slot for its inout parameters (S1 to S4)",
                    return_type.display_name(),
                    op.name
                ),
            ));
        }
        Ok(())
    }

    /// The `ensures` blocks: each names a declared operation (W0401), has 1 to 32
    /// rows (W0602), the operation has no parameter called `result` (W0203), no
    /// row calls an operation or quantifies (W0713), and each row is a `Bool`
    /// over the parameters (the pre-state) and `result` (W0301).
    fn typecheck_ensures(&mut self, ops: &BTreeMap<String, CheckedOp>) -> Result<(), CheckerError> {
        let blocks: Vec<&'a EnsuresDecl<'a>> = self.ensures.values().copied().collect();
        for en in blocks {
            self.charge_work(en.span)?;
            let Some(op) = ops.get(en.op) else {
                return Err(CheckerError {
                    code: DiagnosticCode::W0401,
                    kind: CheckerErrorKind::UnknownBoundOperation(format!(
                        "ensures names `{}`, which is not a declared operation",
                        en.op
                    )),
                    span: en.span,
                });
            };
            if en.rows.len() > MAX_ENSURES_ROWS {
                return Err(CheckerError {
                    code: DiagnosticCode::W0602,
                    kind: CheckerErrorKind::TooManyEnsuresRows {
                        len: en.rows.len(),
                        limit: MAX_ENSURES_ROWS,
                    },
                    span: en.span,
                });
            }
            if op.params.iter().any(|(n, _)| n == "result") {
                return Err(CheckerError {
                    code: DiagnosticCode::W0203,
                    kind: CheckerErrorKind::ShadowedBinding("result".to_string()),
                    span: en.span,
                });
            }
            let mut env: HashMap<String, Type> = op.params.iter().cloned().collect();
            env.insert("result".to_string(), op.return_type.clone());
            let op_names: HashSet<&str> = ops.keys().map(String::as_str).collect();
            for row in &en.rows {
                if let Some(what) = ensures_row_violation(row, &op_names) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0713,
                        kind: CheckerErrorKind::Postcondition(format!(
                            "an ensures row may not {what}"
                        )),
                        span: body_span(row),
                    });
                }
                let ty = self.typecheck_expression(row, &env, Some(&Type::Bool), false)?;
                if ty != Type::Bool {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Bool".to_string(),
                            actual: ty.display_name(),
                        },
                        span: body_span(row),
                    });
                }
            }
            // VER04k 4.13 item 11: the post-state is reachable only through `result`,
            // so a block with no row over it is a function of the pre-state alone.
            let names: HashSet<&str> = ["result"].into_iter().collect();
            let mut seen = BTreeSet::new();
            for row in &en.rows {
                row.mentioned_names(&names, &mut seen);
            }
            if seen.is_empty() {
                return Err(CheckerError {
                    code: DiagnosticCode::W0601,
                    kind: CheckerErrorKind::Postcondition(format!(
                        "no ensures row of `{}` mentions `result`, so the block cannot fail for any subject",
                        en.op
                    )),
                    span: en.span,
                });
            }
        }
        Ok(())
    }

    // ── Pass 5: Type-Check Models ──────────────────────────────────────────

    fn typecheck_models(&mut self) -> Result<BTreeMap<String, CheckedModel>, CheckerError> {
        let mut checked_models = BTreeMap::new();
        let model_decls: Vec<ModelDecl<'a>> = self.models.values().map(|m| (*m).clone()).collect();

        for model in model_decls {
            let mut params = Vec::new();
            let mut env: HashMap<String, Type> = HashMap::new();

            for p in &model.params {
                if env.contains_key(p.name) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0201,
                        kind: CheckerErrorKind::DuplicateParameter(p.name.to_string()),
                        span: p.span,
                    });
                }
                self.check_binder_name(p.name, p.span)?;
                let param_type = self.resolve_type(&p.param_type, &[])?;
                env.insert(p.name.to_string(), param_type.clone());
                params.push((p.name.to_string(), param_type));
            }

            for p in &model.params {
                if let Some(refinement) = &p.refinement {
                    let ref_ty =
                        self.typecheck_expression(refinement, &env, Some(&Type::Bool), false)?;
                    if ref_ty != Type::Bool {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bool".to_string(),
                                actual: ref_ty.display_name(),
                            },
                            span: body_span(refinement),
                        });
                    }
                }
            }

            let target_type = self.resolve_type(&model.target_type, &[])?;

            if let Some(body) = &model.body {
                let body_span = body_span(body);
                let body_type = self.typecheck_expression(body, &env, Some(&target_type), false)?;
                if !body_type.is_assignable_to(&target_type) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: target_type.display_name(),
                            actual: body_type.display_name(),
                        },
                        span: body_span,
                    });
                }

                checked_models.insert(
                    model.name.to_string(),
                    CheckedModel {
                        name: model.name.to_string(),
                        params,
                        target_type,
                        body_type,
                        span: model.span,
                    },
                );
            }
        }

        Ok(checked_models)
    }

    // ── Pass 6: Type-Check Examples and Claims ─────────────────────────────

    fn typecheck_examples_and_claims(&mut self) -> Result<(), CheckerError> {
        for decl in &self.file.declarations {
            match decl {
                Declaration::Example(ex) => {
                    let env = HashMap::new();
                    let ty = self.typecheck_expression(&ex.body, &env, Some(&Type::Bool), true)?;
                    if ty != Type::Bool {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bool".to_string(),
                                actual: ty.display_name(),
                            },
                            span: ex.span,
                        });
                    }
                }
                Declaration::Claim(cl) => {
                    let env = HashMap::new();
                    let ty = self.typecheck_expression(&cl.body, &env, Some(&Type::Bool), true)?;
                    if ty != Type::Bool {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bool".to_string(),
                                actual: ty.display_name(),
                            },
                            span: cl.span,
                        });
                    }
                }
                _ => {}
            }
        }
        self.typecheck_vectors()
    }

    /// WX-E (VER04j section 5.2): the row budget, the columns, and the `holds`
    /// expression of every `vectors` table.
    ///
    /// ```text
    /// rows <= 100,000 per table, 250,000 per document   W0602
    /// rows 0                                            W0601 (nothing to check)
    /// column of a symbolic width (Bytes<n>)             W0710 (no TFV decoding)
    /// column named like a model, op, constructor, ...   W0203
    /// holds: Bool over exactly the columns              W0301 / W0710 (unused)
    /// holds calls no operation                          W0601 (vacuous)
    /// ```
    fn typecheck_vectors(&mut self) -> Result<(), CheckerError> {
        let tables = self.vectors.clone();
        let mut total: u64 = 0;
        for v in tables {
            self.charge_work(v.span)?;
            total = total.saturating_add(v.rows);
            if v.rows > MAX_TABLE_ROWS || total > MAX_DOCUMENT_ROWS {
                return Err(CheckerError {
                    code: DiagnosticCode::W0602,
                    kind: CheckerErrorKind::TableRows {
                        rows: v.rows,
                        limit: if v.rows > MAX_TABLE_ROWS {
                            MAX_TABLE_ROWS
                        } else {
                            MAX_DOCUMENT_ROWS
                        },
                    },
                    span: v.span,
                });
            }
            if v.rows == 0 {
                return Err(CheckerError {
                    code: DiagnosticCode::W0601,
                    kind: CheckerErrorKind::VacuousTable(format!(
                        "table {} declares no rows",
                        v.name
                    )),
                    span: v.span,
                });
            }
            let mut env: HashMap<String, Type> = HashMap::new();
            for c in &v.columns {
                self.check_arm_binder(c.name, c.span, &env)?;
                if has_symbolic_width(&c.ty) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0710,
                        kind: CheckerErrorKind::UndecodableColumn(c.name.to_string()),
                        span: c.span,
                    });
                }
                let ty = self.resolve_type(&c.ty, &[])?;
                env.insert(c.name.to_string(), ty);
            }
            let ty = self.typecheck_expression(&v.holds, &env, Some(&Type::Bool), true)?;
            if ty != Type::Bool {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::TypeMismatch {
                        expected: "Bool".to_string(),
                        actual: ty.display_name(),
                    },
                    span: v.span,
                });
            }
            let ops: HashSet<&str> = self.operations.keys().map(String::as_str).collect();
            if crate::codegen::find_operation_for_version(&v.holds, &ops, self.file.version)
                .is_none()
            {
                return Err(CheckerError {
                    code: DiagnosticCode::W0601,
                    kind: CheckerErrorKind::VacuousTable(format!(
                        "table {} never calls an operation",
                        v.name
                    )),
                    span: v.span,
                });
            }
            let cols: HashSet<&str> = v.columns.iter().map(|c| c.name).collect();
            let mut seen = BTreeSet::new();
            v.holds.mentioned_names(&cols, &mut seen);
            if let Some(c) = v.columns.iter().find(|c| !seen.contains(c.name)) {
                return Err(CheckerError {
                    code: DiagnosticCode::W0710,
                    kind: CheckerErrorKind::UnusedColumn(c.name.to_string()),
                    span: c.span,
                });
            }
        }
        Ok(())
    }

    // ── Pass 7: Check Contracts ────────────────────────────────────────────

    fn check_contracts(&mut self) -> Result<(), CheckerError> {
        // All operations with parameters must have secrecy labels
        for (op_name, op) in &self.operations {
            if !op.params.is_empty() && !self.labels.contains_key(op_name) {
                return Err(CheckerError {
                    code: DiagnosticCode::W0401,
                    kind: CheckerErrorKind::MissingContract(format!(
                        "Missing secrecy labels contract for operation {op_name}"
                    )),
                    span: op.span,
                });
            }
        }

        // Labels
        let label_list: Vec<(String, &'a LabelsDecl<'a>)> =
            self.labels.iter().map(|(k, v)| (k.clone(), *v)).collect();
        for (op_name, lbl) in &label_list {
            let op: &'a OpDecl<'a> = *self.operations.get(op_name).ok_or(CheckerError {
                code: DiagnosticCode::W0401,
                kind: CheckerErrorKind::MissingContract(format!("Unknown op {op_name} in labels")),
                span: lbl.span,
            })?;

            let op_param_names: HashSet<&str> = op.params.iter().map(|p| p.name).collect();
            let mut labeled_params = HashSet::new();

            for row in &lbl.rows {
                if row.name.segments.is_empty() || row.name.segments.len() > 2 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::InvalidContract(format!(
                            "Label target cannot exceed 2 segments: {}",
                            row.name.segments.join(".")
                        )),
                        span: row.span,
                    });
                }
                let first_seg = row.name.segments[0];
                if !op_param_names.contains(first_seg) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::InvalidContract(format!(
                            "Unknown parameter {first_seg} in labels for {op_name}"
                        )),
                        span: row.span,
                    });
                }
                if row.name.segments.len() == 2 {
                    let proj = row.name.segments[1];
                    let record_field = if self.file.version == Version::V1 {
                        let static_names: Vec<String> = op
                            .static_params
                            .iter()
                            .map(|sp| sp.name.to_string())
                            .collect();
                        let pty = op
                            .params
                            .iter()
                            .find(|p| p.name == first_seg)
                            .map(|p| p.param_type.clone());
                        match pty {
                            Some(t) => match self.resolve_type(&t, &static_names)? {
                                Type::Adt(n) => self.adts.get(&n).is_some_and(|a| {
                                    a.is_record && a.ctors[0].fields.iter().any(|(f, _)| f == proj)
                                }),
                                Type::Bool
                                | Type::Int
                                | Type::Nat
                                | Type::U8
                                | Type::U64
                                | Type::U16
                                | Type::U32
                                | Type::I8
                                | Type::I16
                                | Type::I32
                                | Type::I64
                                | Type::Bits(_)
                                | Type::Bytes
                                | Type::FixedBytes(_)
                                | Type::FixedBytesParam(_)
                                | Type::List(_)
                                | Type::Option(_)
                                | Type::Result(..)
                                | Type::ErrorVariant(_)
                                | Type::Tuple(_) => false,
                            },
                            None => false,
                        }
                    } else {
                        false
                    };
                    if !record_field && proj != "contents" && proj != "length" {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0401,
                            kind: CheckerErrorKind::InvalidContract(format!(
                                "Invalid projection .{proj}, expected .contents or .length"
                            )),
                            span: row.span,
                        });
                    }
                }
                labeled_params.insert(first_seg);
            }

            // All operation parameters must have an explicit secrecy label
            for param in &op.params {
                if !labeled_params.contains(param.name) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::MissingContract(format!(
                            "Missing secrecy label for parameter {} in {}",
                            param.name, op_name
                        )),
                        span: lbl.span,
                    });
                }
            }
        }

        // Bounds
        let bounds_list: Vec<BoundDecl<'a>> = self.bounds.values().map(|b| (*b).clone()).collect();
        for bnd in bounds_list {
            let op_name = bnd.name;
            let op = self.operations.get(op_name).ok_or(CheckerError {
                code: DiagnosticCode::W0401,
                kind: CheckerErrorKind::MissingContract(format!("Unknown op {op_name} in bound")),
                span: bnd.span,
            })?;

            let op_params = op.params.clone();
            let op_return = op.return_type.clone();
            let op_static_params: Vec<String> = op
                .static_params
                .iter()
                .map(|sp| sp.name.to_string())
                .collect();
            let mut env = HashMap::new();
            for p in &op_params {
                let ty = self.resolve_type(&p.param_type, &op_static_params)?;
                env.insert(p.name.to_string(), ty);
            }

            for row in &bnd.rows {
                // `output` exists only in a v1 document (the parser already
                // refused it in a v0 one, W0101).
                let v1_metric = self.file.version == Version::V1 && row.name == "output";
                if row.name != "steps" && row.name != "heap" && row.name != "depth" && !v1_metric {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::InvalidContract(format!(
                            "Invalid bound metric {}, expected steps, heap, or depth",
                            row.name
                        )),
                        span: row.span,
                    });
                }
                if v1_metric {
                    // WX-H (section 6.2): the size of a successful result is
                    // defined for byte strings and lists, and for a `Result`
                    // of one of them (its `Ok` payload).
                    let ret = self.resolve_type(&op_return, &op_static_params)?;
                    let sized = |t: &Type| {
                        matches!(
                            t,
                            Type::Bytes
                                | Type::FixedBytes(_)
                                | Type::FixedBytesParam(_)
                                | Type::List(_)
                        )
                    };
                    let ok = match &ret {
                        Type::Result(inner, _) => sized(inner),
                        other @ Type::Bool
                        | other @ Type::Int
                        | other @ Type::Nat
                        | other @ Type::U8
                        | other @ Type::U64
                        | other @ Type::U16
                        | other @ Type::U32
                        | other @ Type::I8
                        | other @ Type::I16
                        | other @ Type::I32
                        | other @ Type::I64
                        | other @ Type::Bits(_)
                        | other @ Type::Bytes
                        | other @ Type::FixedBytes(_)
                        | other @ Type::FixedBytesParam(_)
                        | other @ Type::List(_)
                        | other @ Type::Option(_)
                        | other @ Type::ErrorVariant(_)
                        | other @ Type::Tuple(_)
                        | other @ Type::Adt(_) => sized(other),
                    };
                    if !ok {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bytes, Bytes<N>, List<T> or a Result of one of them \
                                           for an `output` bound"
                                    .to_string(),
                                actual: ret.display_name(),
                            },
                            span: row.span,
                        });
                    }
                }
                let bound_ty =
                    self.typecheck_expression(&row.bound, &env, Some(&Type::Int), false)?;
                if !bound_ty.is_assignable_to(&Type::Int) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::InvalidBoundExpression,
                        span: row.span,
                    });
                }
            }
        }

        // Inputs
        let inputs_list: Vec<InputDecl<'a>> = self.inputs.values().map(|i| (*i).clone()).collect();
        for inp in inputs_list {
            let target_name = inp.target.segments.join(".");
            let parts: Vec<&str> = target_name.split('.').collect();
            if parts.len() != 2 {
                return Err(CheckerError {
                    code: DiagnosticCode::W0401,
                    kind: CheckerErrorKind::InvalidContract(format!(
                        "Invalid input target {target_name}"
                    )),
                    span: inp.span,
                });
            }
            let (op_name, param_name) = (parts[0], parts[1]);
            let (env, op_return_ty) = {
                let op = self.operations.get(op_name).ok_or(CheckerError {
                    code: DiagnosticCode::W0401,
                    kind: CheckerErrorKind::MissingContract(format!(
                        "Unknown op {op_name} in input"
                    )),
                    span: inp.span,
                })?;

                if !op.params.iter().any(|p| p.name == param_name) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::MissingContract(format!(
                            "Unknown parameter {param_name} in input for {op_name}"
                        )),
                        span: inp.span,
                    });
                }

                let op_params = op.params.clone();
                let op_ret = op.return_type.clone();
                let op_static_params: Vec<String> = op
                    .static_params
                    .iter()
                    .map(|sp| sp.name.to_string())
                    .collect();
                let mut env = HashMap::new();
                for p in &op_params {
                    let ty = self.resolve_type(&p.param_type, &op_static_params)?;
                    env.insert(p.name.to_string(), ty);
                }
                let ret_ty = self.resolve_type(&op_ret, &op_static_params)?;
                (env, ret_ty)
            };

            // Strict validation of ensures flags
            for flag in &inp.ensures {
                if *flag != "no_panic" && *flag != "terminates" {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::InvalidContract(format!(
                            "Invalid ensures flag '{flag}', expected 'no_panic' or 'terminates'"
                        )),
                        span: inp.span,
                    });
                }
            }

            // Check rejections
            for rej in &inp.rejections {
                let cond_ty =
                    self.typecheck_expression(&rej.condition, &env, Some(&Type::Bool), false)?;
                if cond_ty != Type::Bool {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Bool".to_string(),
                            actual: cond_ty.display_name(),
                        },
                        span: rej.span,
                    });
                }

                // Verify rejection error variant belongs to op's Result error type
                if rej.error_variant.segments.len() != 2 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0401,
                        kind: CheckerErrorKind::InvalidContract(
                            "Rejection error must be ErrorType.CASE".to_string(),
                        ),
                        span: rej.span,
                    });
                }
                let err_type_name = rej.error_variant.segments[0];
                let err_case = rej.error_variant.segments[1];

                match &op_return_ty {
                    Type::Result(_, expected_err_name) => {
                        if expected_err_name != err_type_name {
                            return Err(CheckerError {
                                code: DiagnosticCode::W0401,
                                kind: CheckerErrorKind::InvalidContract(format!(
                                    "Rejection error {err_type_name} does not match op return error type {expected_err_name}"
                                )),
                                span: rej.span,
                            });
                        }
                    }
                    Type::Bool
                    | Type::Int
                    | Type::Nat
                    | Type::U8
                    | Type::U64
                    | Type::U16
                    | Type::U32
                    | Type::I8
                    | Type::I16
                    | Type::I32
                    | Type::I64
                    | Type::Bits(_)
                    | Type::Bytes
                    | Type::FixedBytes(_)
                    | Type::FixedBytesParam(_)
                    | Type::List(_)
                    | Type::Option(_)
                    | Type::ErrorVariant(_)
                    | Type::Tuple(_)
                    | Type::Adt(_) => {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0401,
                            kind: CheckerErrorKind::InvalidContract(format!(
                                "Op {op_name} does not return Result, cannot declare rejects"
                            )),
                            span: rej.span,
                        });
                    }
                }

                let (variants, _) = self.errors.get(err_type_name).ok_or(CheckerError {
                    code: DiagnosticCode::W0202,
                    kind: CheckerErrorKind::UnboundType(err_type_name.to_string()),
                    span: rej.span,
                })?;

                if !variants.contains(err_case) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundConstructor(format!(
                            "{err_type_name}.{err_case}"
                        )),
                        span: rej.span,
                    });
                }
            }
        }

        // Assumptions
        for decl in &self.file.declarations {
            if let Declaration::Assumptions(AssumptionsDecl::Environment { rows, .. }) = decl {
                let env = HashMap::new();
                for row in rows {
                    let ty = self.typecheck_expression(&row.expr, &env, Some(&Type::Bool), true)?;
                    if ty != Type::Bool {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bool".to_string(),
                                actual: ty.display_name(),
                            },
                            span: row.span,
                        });
                    }
                }
            }
        }

        Ok(())
    }

    // ── Expression Type Checker ────────────────────────────────────────────

    fn typecheck_expression(
        &mut self,
        expr: &Expression<'a>,
        env: &HashMap<String, Type>,
        expected: Option<&Type>,
        allow_ops: bool,
    ) -> Result<Type, CheckerError> {
        let span = body_span(expr);
        self.charge_work(span)?;

        self.enter_scope(span, |this| match expr {
            Expression::Literal { lit, span } => this.typecheck_literal(lit, expected, *span),
            Expression::Reference {
                name,
                widths,
                args,
                span,
            } => this.typecheck_reference(
                name,
                widths,
                args.as_deref(),
                env,
                expected,
                allow_ops,
                *span,
            ),
            Expression::Grouped { inner, .. } => {
                this.typecheck_expression(inner, env, expected, allow_ops)
            }
            Expression::Unary { op, operand, span } => {
                let op_type = this.typecheck_expression(operand, env, None, allow_ops)?;
                match op {
                    UnaryOp::Neg => {
                        if matches!(op_type, Type::Bits(_)) {
                            // VER04w 6: write `bits<N>(0) - a`.
                            Err(bits_w0301(MSG_NEG, *span))
                        } else if op_type == Type::Int || op_type == Type::Nat {
                            Ok(Type::Int)
                        } else if op_type.fixed().is_some_and(FixedTy::signed) {
                            // VER04j section 2.3: wrapping negation of a
                            // signed value; an unsigned `-a` stays rejected
                            // (write `0uN - a`).
                            Ok(op_type)
                        } else {
                            Err(CheckerError {
                                code: DiagnosticCode::W0301,
                                kind: CheckerErrorKind::TypeMismatch {
                                    expected: "Int or Nat".to_string(),
                                    actual: op_type.display_name(),
                                },
                                span: *span,
                            })
                        }
                    }
                    UnaryOp::Not => {
                        if op_type == Type::Bool {
                            Ok(Type::Bool)
                        } else {
                            Err(CheckerError {
                                code: DiagnosticCode::W0301,
                                kind: CheckerErrorKind::TypeMismatch {
                                    expected: "Bool".to_string(),
                                    actual: op_type.display_name(),
                                },
                                span: *span,
                            })
                        }
                    }
                }
            }
            Expression::Binary {
                op,
                left,
                right,
                span,
            } => this.typecheck_binary(*op, left, right, env, allow_ops, *span),
            Expression::Conditional {
                condition,
                then_branch,
                else_branch,
                span,
            } => {
                let cond_ty =
                    this.typecheck_expression(condition, env, Some(&Type::Bool), allow_ops)?;
                if cond_ty != Type::Bool {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Bool".to_string(),
                            actual: cond_ty.display_name(),
                        },
                        span: *span,
                    });
                }
                let then_ty = this.typecheck_expression(then_branch, env, expected, allow_ops)?;
                let else_ty = this.typecheck_expression(else_branch, env, expected, allow_ops)?;

                Type::common_type(&then_ty, &else_ty).ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::IncompatibleBranches {
                        then_type: then_ty.display_name(),
                        else_type: else_ty.display_name(),
                    },
                    span: *span,
                })
            }
            Expression::Match { target, arms, span } => {
                this.typecheck_match(target, arms, env, expected, allow_ops, *span)
            }
            Expression::Quantified {
                is_forall: _,
                binders,
                body,
                span,
            } => {
                let mut local_env = env.clone();
                for b in binders {
                    if local_env.contains_key(b.name) {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0203,
                            kind: CheckerErrorKind::ShadowedBinding(b.name.to_string()),
                            span: b.span,
                        });
                    }
                    this.check_binder_name(b.name, b.span)?;
                    let b_type = this.resolve_type(&b.param_type, &[])?;
                    if let Some(refinement) = &b.refinement {
                        let mut ref_env = local_env.clone();
                        ref_env.insert(b.name.to_string(), b_type.clone());
                        let ref_ty = this.typecheck_expression(
                            refinement,
                            &ref_env,
                            Some(&Type::Bool),
                            allow_ops,
                        )?;
                        if ref_ty != Type::Bool {
                            return Err(CheckerError {
                                code: DiagnosticCode::W0301,
                                kind: CheckerErrorKind::TypeMismatch {
                                    expected: "Bool".to_string(),
                                    actual: ref_ty.display_name(),
                                },
                                span: b.span,
                            });
                        }
                    }
                    local_env.insert(b.name.to_string(), b_type);
                }
                let body_ty =
                    this.typecheck_expression(body, &local_env, Some(&Type::Bool), allow_ops)?;
                if body_ty != Type::Bool {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Bool".to_string(),
                            actual: body_ty.display_name(),
                        },
                        span: *span,
                    });
                }
                Ok(Type::Bool)
            }
            Expression::Tuple { elements, .. } => {
                let component_hints: Vec<Option<Type>> = match expected {
                    Some(Type::Tuple(ts)) if ts.len() == elements.len() => {
                        ts.iter().cloned().map(Some).collect()
                    }
                    // Wildcard audit (slice 3): right for `Bits`; a `Bits` expectation
                    // gives a tuple literal no component hints (it cannot be a tuple).
                    _ => vec![None; elements.len()],
                };
                let mut types = Vec::with_capacity(elements.len());
                for (el, hint) in elements.iter().zip(&component_hints) {
                    types.push(this.typecheck_expression(el, env, hint.as_ref(), allow_ops)?);
                }
                Ok(Type::Tuple(types))
            }
            Expression::Project { base, key, span } => {
                let base_ty = this.typecheck_expression(base, env, None, allow_ops)?;
                this.project_type(&base_ty, *key, *span)
            }
            Expression::List { elements, span } => {
                // WX-D (VER04k section 2.11): a v1 literal is capped before
                // any element is looked at.  v0 is unchanged.
                if this.file.version == Version::V1 && elements.len() > MAX_LIST_LITERAL {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0602,
                        kind: CheckerErrorKind::ListLiteralTooLong {
                            len: elements.len(),
                            limit: MAX_LIST_LITERAL,
                        },
                        span: *span,
                    });
                }
                if elements.is_empty() {
                    if let Some(Type::List(inner)) = expected {
                        return Ok(Type::List(inner.clone()));
                    }
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Non-empty list or contextual List<T>".to_string(),
                            actual: "Empty list".to_string(),
                        },
                        span: *span,
                    });
                }
                let elem_expected = match expected {
                    Some(Type::List(inner)) => Some(inner.as_ref()),
                    // Wildcard audit (slice 3): right for `Bits` (not a list).
                    _ => None,
                };
                let first_ty =
                    this.typecheck_expression(&elements[0], env, elem_expected, allow_ops)?;
                let mut current_elem_ty = first_ty;
                for el in &elements[1..] {
                    let el_ty =
                        this.typecheck_expression(el, env, Some(&current_elem_ty), allow_ops)?;
                    current_elem_ty =
                        Type::common_type(&current_elem_ty, &el_ty).ok_or_else(|| {
                            CheckerError {
                                code: DiagnosticCode::W0301,
                                kind: CheckerErrorKind::TypeMismatch {
                                    expected: current_elem_ty.display_name(),
                                    actual: el_ty.display_name(),
                                },
                                span: *span,
                            }
                        })?;
                }
                Ok(Type::List(Box::new(current_elem_ty)))
            }
        })
    }

    /// The type of `base.key` (VER04j sections 4.3 and 4.4): `t.i` of a tuple
    /// with `i` in range, `r.f` of a record with a field `f`.  A variant that is
    /// not a record cannot be projected (use `match`).
    fn project_type(
        &self,
        base: &Type,
        key: ProjKey<'_>,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        let err = |kind: CheckerErrorKind| CheckerError {
            code: DiagnosticCode::W0301,
            kind,
            span,
        };
        match (base, key) {
            (Type::Tuple(ts), ProjKey::Index(i)) => ts.get(i).cloned().ok_or_else(|| {
                err(CheckerErrorKind::NoSuchField(format!(
                    "component {i} of a {}-tuple",
                    ts.len()
                )))
            }),
            (Type::Adt(name), ProjKey::Field(f)) => {
                let adt = self
                    .adts
                    .get(name)
                    .ok_or_else(|| err(CheckerErrorKind::NoSuchField(format!("{name}.{f}"))))?;
                if !adt.is_record {
                    return Err(err(CheckerErrorKind::ProjectNonRecord(name.clone())));
                }
                adt.ctors[0]
                    .fields
                    .iter()
                    .find(|(n, _)| n == f)
                    .map(|(_, t)| t.clone())
                    .ok_or_else(|| err(CheckerErrorKind::NoSuchField(format!("{name}.{f}"))))
            }
            (Type::Adt(name), ProjKey::Index(_)) => {
                if self.adts.get(name).is_some_and(|a| !a.is_record) {
                    Err(err(CheckerErrorKind::ProjectNonRecord(name.clone())))
                } else {
                    Err(err(CheckerErrorKind::TypeMismatch {
                        expected: "a tuple".to_string(),
                        actual: base.display_name(),
                    }))
                }
            }
            (Type::Tuple(_), ProjKey::Field(_)) => Err(err(CheckerErrorKind::TypeMismatch {
                expected: "a record".to_string(),
                actual: base.display_name(),
            })),
            // Wildcard audit (slice 3): right for `Bits`.  A `Bits` value has no
            // components and no fields (`a.x`, `a.0` are refused: `bit(a, i)` and
            // `extract<hi,lo>(a)` are how a bit is read).
            _ => Err(err(CheckerErrorKind::TypeMismatch {
                expected: "a tuple or record".to_string(),
                actual: base.display_name(),
            })),
        }
    }

    /// Type a constructor application `C(e1, ..., en)` (or the bare nullary
    /// `C`): positional, each argument checked against its field with the v0
    /// subtyping (`Nat <= Int`, `Bytes<N> <= Bytes`) applied per argument.
    #[allow(clippy::too_many_arguments)]
    fn typecheck_constructor(
        &mut self,
        name: &str,
        widths: &[Width<'a>],
        args: Option<&[Expression<'a>]>,
        env: &HashMap<String, Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        let (ty_name, idx) = self.ctor_index[name].clone();
        let fields: Vec<Type> = self.adts[&ty_name].ctors[idx]
            .fields
            .iter()
            .map(|(_, t)| t.clone())
            .collect();
        let arity_err = |actual: usize| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::ArityMismatch {
                expected: fields.len(),
                actual,
            },
            span,
        };
        if !widths.is_empty() {
            return Err(arity_err(widths.len()));
        }
        let list: &[Expression<'a>] = match args {
            None if fields.is_empty() => &[],
            None => return Err(arity_err(0)),
            Some(l) if fields.is_empty() => {
                let _ = l;
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::NullaryWithParens(name.to_string()),
                    span,
                });
            }
            Some(l) => l,
        };
        if list.len() != fields.len() {
            return Err(arity_err(list.len()));
        }
        for (arg, want) in list.iter().zip(&fields) {
            let got = self.typecheck_expression(arg, env, Some(want), allow_ops)?;
            if !got.is_assignable_to(want) {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::TypeMismatch {
                        expected: want.display_name(),
                        actual: got.display_name(),
                    },
                    span,
                });
            }
        }
        Ok(Type::Adt(ty_name))
    }

    fn typecheck_literal(
        &mut self,
        lit: &Literal<'a>,
        expected: Option<&Type>,
        _span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        match lit {
            Literal::Bool(_) => Ok(Type::Bool),
            Literal::U8(_) => Ok(Type::U8),
            Literal::U64(_) => Ok(Type::U64),
            Literal::Fixed(ty, _) => Ok(Type::from_fixed(*ty)),
            Literal::Int(_) => {
                // Wildcard audit (slice 3): right for `Bits`.  An unsuffixed integer
                // literal is `Nat` only where a `Nat` is expected and `Int` otherwise,
                // **never `Bits`**: there is no width inference (VER04w 3.4), so with
                // `a: Bits<4>` the expression `a + 1` is W0301.  A `Bits` value is
                // written `bits<N>(k)`.
                if let Some(Type::Nat) = expected {
                    Ok(Type::Nat)
                } else {
                    Ok(Type::Int)
                }
            }
            Literal::Bytes(hex) => {
                let byte_len = (hex.len() / 2) as u64;
                // Wildcard audit (slice 3): right for `Bits`.  A byte-string literal
                // never becomes `Bits` (`to_bits` / `bits<N>` are the only ways in).
                if let Some(Type::FixedBytes(n)) = expected {
                    if byte_len == *n {
                        return Ok(Type::FixedBytes(*n));
                    }
                }
                // Inward flow like `Int`: a literal in `Bytes` position is
                // an unbounded byte string (a pilot example's `[b"00"]`
                // must be a `List<Bytes>`, not a `List<Bytes<1>>`).
                if let Some(Type::Bytes) = expected {
                    return Ok(Type::Bytes);
                }
                Ok(Type::FixedBytes(byte_len))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn typecheck_reference(
        &mut self,
        name: &QualifiedName<'a>,
        widths: &[Width<'a>],
        args: Option<&[Expression<'a>]>,
        env: &HashMap<String, Type>,
        expected: Option<&Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        // WX-A: `x.f` with a binder head is projection (VER04j section 4.3);
        // it wins over an error constructor of the same spelling.
        if self.file.version == Version::V1 && name.segments.len() >= 2 {
            if let Some(head) = env.get(name.segments[0]) {
                if args.is_some() || !widths.is_empty() {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 0,
                            actual: args.map_or(widths.len(), <[_]>::len),
                        },
                        span,
                    });
                }
                let mut ty = head.clone();
                for seg in &name.segments[1..] {
                    ty = self.project_type(&ty, ProjKey::Field(seg), span)?;
                }
                return Ok(ty);
            }
        }

        // Multi-segment name: could be ErrorName.VARIANT
        if name.segments.len() == 2 {
            let (err_name, variant) = (name.segments[0], name.segments[1]);
            if let Some((variants, _)) = self.errors.get(err_name) {
                if variants.contains(variant) {
                    return Ok(Type::ErrorVariant(format!("{err_name}.{variant}")));
                } else {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundConstructor(format!("{err_name}.{variant}")),
                        span,
                    });
                }
            }
        }

        // E21 (VER04k section 9.1): a dotted name is an error case (above) or
        // a v1 binder projection (above), nothing else.  Every later step
        // resolves a name by its first segment, so without this refusal
        // `g.x(a)` would be typed as the model call `g(a)`, `a.foo` as the
        // binder `a` and `Some.x(a)` as `Some(a)` -- while the evaluator reads
        // any unrecognised two-segment name as the error value
        // `Err(("g", "x"))`, which an example would then carry into a test
        // vector as an error id no declaration has.  v0 and v1 alike: such a
        // v0 document checked but never meant what its type said.
        //
        //   segments   head                          meaning
        //   1          anything                      steps 1-4 below
        //   2          a declared error E            E.CASE (above)
        //   >= 2       a binder in scope (v1 only)   projection (above)
        //   >= 2       anything else                 W0202 UnboundName
        if name.segments.len() != 1 {
            return Err(CheckerError {
                code: DiagnosticCode::W0202,
                kind: CheckerErrorKind::UnboundName(name.segments.join(".")),
                span,
            });
        }

        let first = name.segments[0];

        // 1. Check local environment binders
        if let Some(ty) = env.get(first) {
            if args.is_none() && widths.is_empty() {
                return Ok(ty.clone());
            }
        }

        // 1b. WX-A constructors (a name is a constructor only if declared).
        if name.segments.len() == 1 && self.ctor_index.contains_key(first) {
            return self.typecheck_constructor(first, widths, args, env, allow_ops, span);
        }

        // 2a'. The five hardware built-ins (VER04w 3.5), in scope only in a
        // `profile hardware` document.  In every other document these are ordinary
        // names, so a pure v1 document may still call its own model `extract`.
        if self.file.profile.is_hardware_family() && HARDWARE_FUNCTIONS.contains(&first) {
            return self.typecheck_hardware_builtin(first, widths, args, env, allow_ops, span);
        }

        // 2a. v1 built-ins (WX-B/WX-C), in scope only in a v1 document.
        if self.file.version == Version::V1
            && name.segments.len() == 1
            && (V1_FUNCTIONS.contains(&first) || first == "div")
        {
            return self.typecheck_v1_builtin(first, widths, args, env, expected, allow_ops, span);
        }

        // 2. Built-in constructors and functions
        match first {
            "Some" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 1,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 1,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                // Wildcard audit (slice 3): the `_` arms of `Some`, `Ok`, `Err` and `None`
                // below are right for `Bits`: a `Bits` expectation is no `Option` /
                // `Result`, so there is no inward hint, and the wrapper's own type is
                // then compared with the expectation by the caller (a mismatch, W0301).
                let inner_expected = match expected {
                    Some(Type::Option(inner)) => Some(inner.as_ref()),
                    _ => None,
                };
                let inner_ty =
                    self.typecheck_expression(&args[0], env, inner_expected, allow_ops)?;
                return Ok(Type::Option(Box::new(inner_ty)));
            }
            "None" => {
                if let Some(Type::Option(inner)) = expected {
                    return Ok(Type::Option(inner.clone()));
                }
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::TypeMismatch {
                        expected: "Contextual Option<T>".to_string(),
                        actual: "None".to_string(),
                    },
                    span,
                });
            }
            "Ok" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 1,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 1,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let (inner_expected, err_name) = match expected {
                    Some(Type::Result(inner, err)) => (Some(inner.as_ref()), err.clone()),
                    _ => (None, "UnknownError".to_string()),
                };
                let inner_ty =
                    self.typecheck_expression(&args[0], env, inner_expected, allow_ops)?;
                return Ok(Type::Result(Box::new(inner_ty), err_name));
            }
            "Err" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 1,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 1,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let arg_ty = self.typecheck_expression(&args[0], env, None, allow_ops)?;
                if let Type::ErrorVariant(ev) = arg_ty {
                    let err_type = ev.split('.').next().unwrap_or(&ev).to_string();
                    // Wildcard audit (slice 3): the default `Type::Bool` is right for
                    // `Bits`.  `Err(e)` with no `Result` expectation (a `Bits` one
                    // included) is typed `Result<Bool, E>`, which is not assignable to a
                    // `Bits<N>`, so it is refused where it is used (W0301).
                    let ok_type = match expected {
                        Some(Type::Result(ok, _)) => ok.clone(),
                        _ => Box::new(Type::Bool),
                    };
                    return Ok(Type::Result(ok_type, err_type));
                } else {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "ErrorVariant".to_string(),
                            actual: arg_ty.display_name(),
                        },
                        span,
                    });
                }
            }
            "len" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 1,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 1,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let arg_ty = self.typecheck_expression(&args[0], env, None, allow_ops)?;
                match arg_ty {
                    Type::Bytes
                    | Type::FixedBytes(_)
                    | Type::FixedBytesParam(_)
                    | Type::List(_) => {
                        return Ok(Type::Nat);
                    }
                    Type::Bool
                    | Type::Int
                    | Type::Nat
                    | Type::U8
                    | Type::U64
                    | Type::U16
                    | Type::U32
                    | Type::I8
                    | Type::I16
                    | Type::I32
                    | Type::I64
                    | Type::Bits(_)
                    | Type::Option(_)
                    | Type::Result(..)
                    | Type::ErrorVariant(_)
                    | Type::Tuple(_)
                    | Type::Adt(_) => {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Bytes or List<T>".to_string(),
                                actual: arg_ty.display_name(),
                            },
                            span,
                        });
                    }
                }
            }
            "at" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 2,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 2 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 2,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let seq_ty = self.typecheck_expression(&args[0], env, None, allow_ops)?;
                let idx_ty =
                    self.typecheck_expression(&args[1], env, Some(&Type::Nat), allow_ops)?;
                if !idx_ty.is_assignable_to(&Type::Nat) && idx_ty != Type::Int {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Nat or Int".to_string(),
                            actual: idx_ty.display_name(),
                        },
                        span,
                    });
                }
                match seq_ty {
                    Type::List(inner) => return Ok(Type::Option(inner)),
                    Type::Bytes | Type::FixedBytes(_) | Type::FixedBytesParam(_) => {
                        return Ok(Type::Option(Box::new(Type::U8)));
                    }
                    Type::Bool
                    | Type::Int
                    | Type::Nat
                    | Type::U8
                    | Type::U64
                    | Type::U16
                    | Type::U32
                    | Type::I8
                    | Type::I16
                    | Type::I32
                    | Type::I64
                    | Type::Bits(_)
                    | Type::Option(_)
                    | Type::Result(..)
                    | Type::ErrorVariant(_)
                    | Type::Tuple(_)
                    | Type::Adt(_) => {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Sequence (Bytes or List<T>)".to_string(),
                                actual: seq_ty.display_name(),
                            },
                            span,
                        });
                    }
                }
            }
            "concat" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 2,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 2 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 2,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let a_ty = self.typecheck_expression(&args[0], env, None, allow_ops)?;
                let b_ty = self.typecheck_expression(&args[1], env, None, allow_ops)?;
                match (&a_ty, &b_ty) {
                    // VER04w 3.5: `concat(a, b)` on `Bits` puts `a` high and needs
                    // `A + B <= 16`.
                    (Type::Bits(wa), Type::Bits(wb)) => {
                        let (ta, tb) = BitsTy::new(*wa)
                            .zip(BitsTy::new(*wb))
                            .ok_or_else(|| bad_width(span))?;
                        return match ta.concat(tb) {
                            Some(t) => Ok(Type::Bits(t.width())),
                            None => Err(bits_w0301(
                                format!(
                                    "concat of Bits<{wa}> and Bits<{wb}> is wider than {MAX_BITS_WIDTH} bits"
                                ),
                                span,
                            )),
                        };
                    }
                    (Type::FixedBytes(m), Type::FixedBytes(n)) => {
                        let sum = m.checked_add(*n).ok_or(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::ArithmeticOverflow(
                                "concat FixedBytes width overflow".to_string(),
                            ),
                            span,
                        })?;
                        return Ok(Type::FixedBytes(sum));
                    }
                    (Type::Bytes, Type::Bytes)
                    | (Type::FixedBytes(_), Type::Bytes)
                    | (Type::Bytes, Type::FixedBytes(_))
                    | (Type::FixedBytesParam(_), Type::Bytes)
                    | (Type::Bytes, Type::FixedBytesParam(_))
                    | (Type::FixedBytesParam(_), Type::FixedBytes(_))
                    | (Type::FixedBytes(_), Type::FixedBytesParam(_))
                    | (Type::FixedBytesParam(_), Type::FixedBytesParam(_)) => {
                        return Ok(Type::Bytes);
                    }
                    (Type::List(ia), Type::List(ib)) => {
                        let common = Type::common_type(ia, ib).ok_or(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: ia.display_name(),
                                actual: ib.display_name(),
                            },
                            span,
                        })?;
                        return Ok(Type::List(Box::new(common)));
                    }
                    // Wildcard audit (slice 3): right for `Bits`.  The `Bits` arm is
                    // above; `concat` of a `Bits` with anything that is not a `Bits`
                    // (a `Bytes`, a list, an `Int`) is not matching sequences: W0301.
                    _ => {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::TypeMismatch {
                                expected: "Matching sequences".to_string(),
                                actual: format!("{}, {}", a_ty.display_name(), b_ty.display_name()),
                            },
                            span,
                        });
                    }
                }
            }
            "fixed" => {
                if widths.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 1,
                            actual: widths.len(),
                        },
                        span,
                    });
                }
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 1,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 1,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let b_ty = self.typecheck_expression(&args[0], env, None, allow_ops)?;
                if !b_ty.is_assignable_to(&Type::Bytes) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Bytes".to_string(),
                            actual: b_ty.display_name(),
                        },
                        span,
                    });
                }
                let width_type = match &widths[0] {
                    Width::Literal(n) => Type::FixedBytes(*n),
                    Width::Named(name) => Type::FixedBytesParam(name.to_string()),
                };
                return Ok(Type::Option(Box::new(width_type)));
            }
            "div" => {
                let args = args.ok_or(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 2,
                        actual: 0,
                    },
                    span,
                })?;
                if args.len() != 2 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::ArityMismatch {
                            expected: 2,
                            actual: args.len(),
                        },
                        span,
                    });
                }
                let a_ty = self.typecheck_expression(&args[0], env, None, allow_ops)?;
                let b_ty = self.typecheck_expression(&args[1], env, None, allow_ops)?;
                if !a_ty.is_assignable_to(&Type::Int) || !b_ty.is_assignable_to(&Type::Int) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Int or Nat".to_string(),
                            actual: format!("{}, {}", a_ty.display_name(), b_ty.display_name()),
                        },
                        span,
                    });
                }
                return Ok(Type::Option(Box::new(Type::Int)));
            }
            _ => {}
        }

        // 3. Model functions
        if let Some(model) = self.models.get(first).copied() {
            let actual_args = args.ok_or(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::ArityMismatch {
                    expected: model.params.len(),
                    actual: 0,
                },
                span,
            })?;
            if actual_args.len() != model.params.len() {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: model.params.len(),
                        actual: actual_args.len(),
                    },
                    span,
                });
            }
            let model_params = model.params.clone();
            let model_target_type = model.target_type.clone();
            for (arg_expr, param) in actual_args.iter().zip(&model_params) {
                let expected_param_ty = self.resolve_type(&param.param_type, &[])?;
                let actual_ty =
                    self.typecheck_expression(arg_expr, env, Some(&expected_param_ty), allow_ops)?;
                if !actual_ty.is_assignable_to(&expected_param_ty) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: expected_param_ty.display_name(),
                            actual: actual_ty.display_name(),
                        },
                        span,
                    });
                }
            }
            return self.resolve_type(&model_target_type, &[]);
        }

        // 4. Public operations
        if let Some(op) = self.operations.get(first).copied() {
            if !allow_ops {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ModelCallsOperation(first.to_string()),
                    span,
                });
            }
            let actual_args = args.ok_or(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::ArityMismatch {
                    expected: op.params.len(),
                    actual: 0,
                },
                span,
            })?;
            if actual_args.len() != op.params.len() {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: op.params.len(),
                        actual: actual_args.len(),
                    },
                    span,
                });
            }

            // Map static parameters
            let mut static_map: HashMap<String, u64> = HashMap::new();
            if widths.len() != op.static_params.len() {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: op.static_params.len(),
                        actual: widths.len(),
                    },
                    span,
                });
            }
            let op_static_params = op.static_params.clone();
            for (w, sp) in widths.iter().zip(&op_static_params) {
                match w {
                    Width::Literal(n) => {
                        static_map.insert(sp.name.to_string(), *n);
                    }
                    Width::Named(name) => {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0202,
                            kind: CheckerErrorKind::UnboundName((*name).to_string()),
                            span,
                        });
                    }
                }
            }

            let op_params = op.params.clone();
            let op_ret = op.return_type.clone();
            for (arg_expr, param) in actual_args.iter().zip(&op_params) {
                let resolved_param_ty = self.instantiate_type(&param.param_type, &static_map)?;
                let actual_ty =
                    self.typecheck_expression(arg_expr, env, Some(&resolved_param_ty), allow_ops)?;
                if !actual_ty.is_assignable_to(&resolved_param_ty) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: resolved_param_ty.display_name(),
                            actual: actual_ty.display_name(),
                        },
                        span,
                    });
                }
            }

            return self.instantiate_type(&op_ret, &static_map);
        }

        Err(CheckerError {
            code: DiagnosticCode::W0202,
            kind: CheckerErrorKind::UnboundName(first.to_string()),
            span,
        })
    }

    // ── WX-B / WX-C built-ins (VER04j sections 2.3, 3.2, 3.3) ──────────────

    /// Type a call to a v1 built-in function.  Every rule is a row of the
    /// specification tables; an operand that does not fit is W0301 and the
    /// result type is the table's `Result` column.
    ///
    /// ```text
    /// widen<T>(x)            x: F, range(x) within range(T)   -> T
    /// wrap<T>(x)             x: F | Int | Nat                 -> T
    /// try<T>(x)              x: F | Int | Nat                 -> Option<T>
    /// to_int(x) / to_nat(x)  x: F  /  x: unsigned F           -> Int / Nat
    /// max_value<T>()         (no operands)                    -> T
    /// checked_add(a, b)      T, T                             -> Option<T>
    /// div(a, b)  rem(a, b)   unsigned T, T                    -> Option<T>
    ///                        Int|Nat, Int|Nat                 -> Option<Int>
    ///                        signed: rejected (floor vs trunc is a trap)
    /// div_trunc rem_trunc    signed T, T                      -> Option<T>
    /// unwrap_or(o, d)        Option<T>, T                     -> T
    /// imin(a, b)  imax(a, b) Int|Nat, Int|Nat                 -> Int
    /// bit_and(a, b) ...      T, T                             -> T
    /// shl(a, n) shr rotl ... T, Nat                           -> T
    /// sar(a, n)              signed T, Nat                    -> T
    /// popcount(a) clz ctz    T                                -> Nat
    /// bit(a, i)              T, Nat                           -> Bool
    /// be_bytes(a) le_bytes   T                                -> Bytes<w/8>
    /// from_be<T>(b)          Bytes<w/8>                       -> T
    /// ```
    #[allow(clippy::too_many_arguments)]
    fn typecheck_v1_builtin(
        &mut self,
        name: &str,
        widths: &[Width<'a>],
        args: Option<&[Expression<'a>]>,
        env: &HashMap<String, Type>,
        expected: Option<&Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        // WX-D: the five D2 names are reserved but refused, before any operand
        // is looked at; the seven D1 forms have their own rules below.
        if WXD_D2.contains(&name) {
            return Err(CheckerError {
                code: DiagnosticCode::W0202,
                kind: CheckerErrorKind::NotYetImplemented(name.to_string()),
                span,
            });
        }
        if WXD_D1.contains(&name) {
            return self.typecheck_wxd_d1(name, widths, args, env, expected, allow_ops, span);
        }
        let mismatch = |expected: &str, actual: String| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::TypeMismatch {
                expected: expected.to_string(),
                actual,
            },
            span,
        };
        // The static type argument of `widen<T>`, `max_value<T>`, ...
        let static_ty = |widths: &[Width<'a>]| -> Result<FixedTy, CheckerError> {
            match widths {
                [Width::Named(n)] => FixedTy::from_name(n)
                    .ok_or_else(|| mismatch("fixed-width type argument", (*n).to_string())),
                [Width::Literal(n)] => Err(mismatch("fixed-width type argument", format!("{n}"))),
                other => Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::ArityMismatch {
                        expected: 1,
                        actual: other.len(),
                    },
                    span,
                }),
            }
        };
        let wants_static = matches!(
            name,
            "widen" | "wrap" | "try" | "max_value" | "min_value" | "from_be" | "from_le"
        );
        if !wants_static && !widths.is_empty() {
            return Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::ArityMismatch {
                    expected: 0,
                    actual: widths.len(),
                },
                span,
            });
        }
        let arity = match name {
            "max_value" | "min_value" => 0,
            "widen" | "wrap" | "try" | "to_int" | "to_nat" | "bit_not" | "popcount" | "clz"
            | "ctz" | "be_bytes" | "le_bytes" | "from_be" | "from_le" => 1,
            _ => 2,
        };
        let list = args.ok_or(CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::ArityMismatch {
                expected: arity,
                actual: 0,
            },
            span,
        })?;
        if list.len() != arity {
            return Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::ArityMismatch {
                    expected: arity,
                    actual: list.len(),
                },
                span,
            });
        }

        match name {
            "max_value" | "min_value" => Ok(Type::from_fixed(static_ty(widths)?)),
            "widen" | "wrap" | "try" => {
                let target = static_ty(widths)?;
                let x = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                let ok_operand = match x.fixed() {
                    Some(src) => name != "widen" || src.widens_to(target),
                    None => name != "widen" && x.is_assignable_to(&Type::Int),
                };
                if !ok_operand {
                    return Err(mismatch(
                        if name == "widen" {
                            "fixed-width operand whose range is contained in the target"
                        } else {
                            "fixed-width, Int or Nat operand"
                        },
                        x.display_name(),
                    ));
                }
                let t = Type::from_fixed(target);
                Ok(if name == "try" {
                    Type::Option(Box::new(t))
                } else {
                    t
                })
            }
            "to_int" | "to_nat" => {
                let x = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                // `to_nat` is overloaded on `Bits` (VER04w 3.5); `to_int` is not (a
                // `Bits` value has no sign), so it falls through to the refusal below.
                if let (Type::Bits(n), "to_nat") = (&x, name) {
                    return self.typecheck_bits_overload(name, *n, list, env, allow_ops, span);
                }
                match x.fixed() {
                    Some(f) if name == "to_int" || !f.signed() => Ok(if name == "to_int" {
                        Type::Int
                    } else {
                        Type::Nat
                    }),
                    _ => Err(mismatch(
                        if name == "to_int" {
                            "fixed-width operand"
                        } else {
                            "unsigned fixed-width operand"
                        },
                        x.display_name(),
                    )),
                }
            }
            "from_be" | "from_le" => {
                let target = static_ty(widths)?;
                let b = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                match b {
                    // A dynamic Bytes is rejected on purpose: there is no
                    // implicit truncation or padding (use `fixed<N>` first).
                    Type::FixedBytes(n) if n == target.bytes() => Ok(Type::from_fixed(target)),
                    other @ Type::Bool
                    | other @ Type::Int
                    | other @ Type::Nat
                    | other @ Type::U8
                    | other @ Type::U64
                    | other @ Type::U16
                    | other @ Type::U32
                    | other @ Type::I8
                    | other @ Type::I16
                    | other @ Type::I32
                    | other @ Type::I64
                    | other @ Type::Bits(_)
                    | other @ Type::Bytes
                    | other @ Type::FixedBytes(_)
                    | other @ Type::FixedBytesParam(_)
                    | other @ Type::List(_)
                    | other @ Type::Option(_)
                    | other @ Type::Result(..)
                    | other @ Type::ErrorVariant(_)
                    | other @ Type::Tuple(_)
                    | other @ Type::Adt(_) => Err(mismatch(
                        &format!("Bytes<{}>", target.bytes()),
                        other.display_name(),
                    )),
                }
            }
            // WX-H: total `Int` helpers for bound expressions (section 6.2).
            "imin" | "imax" => {
                for operand in list {
                    let t = self.typecheck_expression(operand, env, Some(&Type::Int), allow_ops)?;
                    if !t.is_assignable_to(&Type::Int) {
                        return Err(mismatch("Int or Nat operand", t.display_name()));
                    }
                }
                Ok(Type::Int)
            }
            "unwrap_or" => {
                let o = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                // Wildcard audit (slice 3): the `let ... else` is right for `Bits`
                // (not an `Option`: W0301).
                let Type::Option(inner) = o else {
                    return Err(mismatch("Option<T>", o.display_name()));
                };
                let d = self.typecheck_expression(&list[1], env, Some(&inner), allow_ops)?;
                if !d.is_assignable_to(&inner) {
                    return Err(mismatch(&inner.display_name(), d.display_name()));
                }
                Ok(*inner)
            }
            "div" | "rem" => {
                let a = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                if let Type::Bits(n) = a {
                    return self.typecheck_bits_overload(name, n, list, env, allow_ops, span);
                }
                let b = self.typecheck_expression(&list[1], env, Some(&a), allow_ops)?;
                match (a.fixed(), b.fixed()) {
                    (Some(f), Some(g)) if f == g && !f.signed() => {
                        Ok(Type::Option(Box::new(a)))
                    }
                    (Some(f), Some(g)) if f == g => Err(mismatch(
                        "unsigned fixed-width operands (a signed model must say div_trunc/rem_trunc)",
                        a.display_name(),
                    )),
                    (None, None)
                        if a.is_assignable_to(&Type::Int) && b.is_assignable_to(&Type::Int) =>
                    {
                        Ok(Type::Option(Box::new(Type::Int)))
                    }
                    _ => Err(mismatch(
                        &format!("matching operands, got {}", a.display_name()),
                        b.display_name(),
                    )),
                }
            }
            "div_trunc" | "rem_trunc" | "checked_add" | "checked_sub" | "checked_mul"
            | "bit_and" | "bit_or" | "bit_xor" => {
                let a = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                // VER04w 3.5 and 6: `bit_and bit_or bit_xor` and the division family
                // are overloaded on `Bits`.  `checked_*` is not: it falls through to
                // the "fixed-width operand" refusal below.
                if let Type::Bits(n) = a {
                    if !name.starts_with("checked_") {
                        return self.typecheck_bits_overload(name, n, list, env, allow_ops, span);
                    }
                }
                let b = self.typecheck_expression(&list[1], env, Some(&a), allow_ops)?;
                let f = a
                    .fixed()
                    .ok_or_else(|| mismatch("fixed-width operand", a.display_name()))?;
                if a != b {
                    return Err(mismatch(&a.display_name(), b.display_name()));
                }
                if name.ends_with("_trunc") && !f.signed() {
                    return Err(mismatch("signed fixed-width operands", a.display_name()));
                }
                Ok(if name.starts_with("bit_") {
                    a
                } else {
                    Type::Option(Box::new(a))
                })
            }
            "bit_not" | "popcount" | "clz" | "ctz" | "be_bytes" | "le_bytes" => {
                let a = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                // `bit_not` is overloaded on `Bits`; `popcount clz ctz` are refused by
                // name (VER04w 6); `be_bytes le_bytes` fall through to the refusal below.
                if let Type::Bits(n) = a {
                    if !name.ends_with("_bytes") {
                        return self.typecheck_bits_overload(name, n, list, env, allow_ops, span);
                    }
                }
                let f = a
                    .fixed()
                    .ok_or_else(|| mismatch("fixed-width operand", a.display_name()))?;
                Ok(match name {
                    "bit_not" => a,
                    "popcount" | "clz" | "ctz" => Type::Nat,
                    _ => Type::FixedBytes(f.bytes()),
                })
            }
            // shl shr sar rotl rotr bit: the count is a mathematical Nat.
            _ => {
                let a = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                // `shl shr sar bit` are overloaded on `Bits` (the count is a literal);
                // `rotl rotr` are refused by name.  Decided before the count is typed.
                if let Type::Bits(w) = a {
                    return self.typecheck_bits_overload(name, w, list, env, allow_ops, span);
                }
                let n = self.typecheck_expression(&list[1], env, Some(&Type::Nat), allow_ops)?;
                let f = a
                    .fixed()
                    .ok_or_else(|| mismatch("fixed-width operand", a.display_name()))?;
                if n != Type::Nat {
                    return Err(mismatch("Nat shift count or bit index", n.display_name()));
                }
                if name == "sar" && !f.signed() {
                    return Err(mismatch(
                        "signed operand (a logical shift is spelled shr)",
                        a.display_name(),
                    ));
                }
                Ok(if name == "bit" { Type::Bool } else { a })
            }
        }
    }

    // ── The hardware profile's built-ins (VER04w 3.5, 4.2, 6) ───────────────

    /// A shift count or bit index: an integer **literal**, any `u64` (VER04w 3.5).
    ///
    /// The checker does no constant folding, so anything else is W0811.  The one
    /// exception is a *`Bits` count of a shift*, which section 6 refuses by name
    /// before the literal rule applies (`shift` is true for `shl shr sar`).
    fn bits_literal_count(
        &mut self,
        e: &Expression<'a>,
        what: &str,
        shift: bool,
        env: &HashMap<String, Type>,
        allow_ops: bool,
    ) -> Result<u64, CheckerError> {
        if let Expression::Literal {
            lit: Literal::Int(n),
            ..
        } = e
        {
            return Ok(*n);
        }
        let span = body_span(e);
        let t = self.typecheck_expression(e, env, Some(&Type::Nat), allow_ops)?;
        if shift && matches!(t, Type::Bits(_)) {
            return Err(bits_w0301(MSG_SHIFT_BY_BITS, span));
        }
        Err(bad_count(what, span))
    }

    /// An operand that must be a `Bits<N>`: its type, or W0301.
    fn bits_operand(
        &mut self,
        e: &Expression<'a>,
        env: &HashMap<String, Type>,
        allow_ops: bool,
    ) -> Result<BitsTy, CheckerError> {
        let span = body_span(e);
        let t = self.typecheck_expression(e, env, None, allow_ops)?;
        match t {
            Type::Bits(n) => BitsTy::new(n).ok_or_else(|| bad_width(span)),
            other => Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::TypeMismatch {
                    expected: "Bits<N>".to_string(),
                    actual: other.display_name(),
                },
                span,
            }),
        }
    }

    /// `bits<N>(k)  to_bits<N>(x)  extract<hi,lo>(a)  zext<M>(a)  sext<M>(a)`.
    ///
    /// ```text
    ///   bits<N>(k)         k: integer literal, k < 2^N                  -> Bits<N>
    ///   to_bits<N>(x)      x: Nat | Int | any fixed-width type           -> Bits<N>
    ///   extract<hi,lo>(a)  a: Bits<N>, lo <= hi < N                     -> Bits<hi-lo+1>
    ///   zext<M>(a)         a: Bits<N>, N <= M <= 16                     -> Bits<M>
    ///   sext<M>(a)         a: Bits<N>, N <= M <= 16                     -> Bits<M>
    /// ```
    ///
    /// Order of checks: argument counts (W0301), then the written static arguments
    /// (W0811, "the one width rule"), then the operand (W0301), then the relation
    /// between the widths (W0301).  Every static argument is a `u64` and is
    /// range-checked before any narrowing (VER04w 4.2).
    fn typecheck_hardware_builtin(
        &mut self,
        name: &str,
        widths: &[Width<'a>],
        args: Option<&[Expression<'a>]>,
        env: &HashMap<String, Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        if name == "set" {
            return self.typecheck_set(widths, args, env, allow_ops, span);
        }
        let want_widths = if name == "extract" { 2 } else { 1 };
        let arity = |expected: usize, actual: usize| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::ArityMismatch { expected, actual },
            span,
        };
        if widths.len() != want_widths {
            return Err(arity(want_widths, widths.len()));
        }
        let list = args.ok_or_else(|| arity(1, 0))?;
        if list.len() != 1 {
            return Err(arity(1, list.len()));
        }
        let mismatch = |expected: &str, actual: String| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::TypeMismatch {
                expected: expected.to_string(),
                actual,
            },
            span,
        };
        // A written static argument is an integer literal; a name is W0811.
        let literal = |w: &Width<'a>, on_bad: fn((usize, usize)) -> CheckerError| match w {
            Width::Literal(n) => Ok(*n),
            Width::Named(_) => Err(on_bad(span)),
        };
        match name {
            "bits" => {
                let t = BitsTy::from_written(literal(&widths[0], bad_width)?)
                    .ok_or_else(|| bad_width(span))?;
                match &list[0] {
                    Expression::Literal {
                        lit: Literal::Int(k),
                        ..
                    } if t.contains(*k) => Ok(Type::Bits(t.width())),
                    Expression::Literal {
                        lit: Literal::Int(k),
                        span: lit_span,
                    } => Err(bits_w0301(
                        format!("the literal {k} does not fit in Bits<{}>", t.width()),
                        *lit_span,
                    )),
                    other => Err(bits_w0301(
                        "bits<N>(k) needs an integer literal k (no width inference)",
                        body_span(other),
                    )),
                }
            }
            "to_bits" => {
                let t = BitsTy::from_written(literal(&widths[0], bad_width)?)
                    .ok_or_else(|| bad_width(span))?;
                let x = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                if x.is_assignable_to(&Type::Int) || x.fixed().is_some() {
                    Ok(Type::Bits(t.width()))
                } else {
                    Err(mismatch(
                        "Nat, Int or a fixed-width operand",
                        x.display_name(),
                    ))
                }
            }
            "extract" => {
                let hi = bits::checked_bound(literal(&widths[0], bad_bound)?)
                    .ok_or_else(|| bad_bound(span))?;
                let lo = bits::checked_bound(literal(&widths[1], bad_bound)?)
                    .ok_or_else(|| bad_bound(span))?;
                let a = self.bits_operand(&list[0], env, allow_ops)?;
                match a.extract(hi, lo) {
                    Some(t) => Ok(Type::Bits(t.width())),
                    None => Err(bits_w0301(
                        format!(
                            "extract<{hi},{lo}> needs lo <= hi < {} for a Bits<{}> operand",
                            a.width(),
                            a.width()
                        ),
                        span,
                    )),
                }
            }
            // "zext" | "sext": `M` is the TARGET width (VER04w 5.2, trap 2).
            _ => {
                let m = BitsTy::from_written(literal(&widths[0], bad_width)?)
                    .ok_or_else(|| bad_width(span))?;
                let a = self.bits_operand(&list[0], env, allow_ops)?;
                match a.extend_to(m.width()) {
                    Some(t) => Ok(Type::Bits(t.width())),
                    None => Err(bits_w0301(
                        format!(
                            "{name}<{}> cannot narrow a Bits<{}> operand",
                            m.width(),
                            a.width()
                        ),
                        span,
                    )),
                }
            }
        }
    }

    /// `set<f>(r, e)` and `set<i>(t, e)` (VER04y 3.5): a copy of a record or tuple
    /// with one field or component replaced.
    ///
    /// ```text
    ///   set<acc>(s, e)     s: a record with a field `acc`;  e: that field's type
    ///   set<0>(t, e)       t: a tuple with a component 0;   e: that component's type
    ///   result type        the type of s (the other fields are as they were)
    /// ```
    ///
    /// Order of checks: the count of static arguments and operands (W0301), then the
    /// aggregate operand, then the static argument against its type, then `e` against
    /// the field.  Every refusal is W0301; the parser has already refused a static
    /// argument that is neither a name nor a literal.  `set` is wiring, not logic: it
    /// costs no gate when the bit-blaster lowers it (VER04y 3.6).
    fn typecheck_set(
        &mut self,
        widths: &[Width<'a>],
        args: Option<&[Expression<'a>]>,
        env: &HashMap<String, Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        let arity = |expected: usize, actual: usize| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::ArityMismatch { expected, actual },
            span,
        };
        if widths.len() != 1 {
            return Err(arity(1, widths.len()));
        }
        let list = args.ok_or_else(|| arity(2, 0))?;
        if list.len() != 2 {
            return Err(arity(2, list.len()));
        }
        let base = self.typecheck_expression(&list[0], env, None, allow_ops)?;
        let key = match &widths[0] {
            Width::Named(f) => ProjKey::Field(f),
            // A component index that does not fit `usize` names no component.
            Width::Literal(i) => ProjKey::Index(usize::try_from(*i).unwrap_or(usize::MAX)),
        };
        // `project_type` is the one place that knows which keys a record or a tuple
        // has, so `set` refuses exactly what a projection refuses.
        let field = self.project_type(&base, key, span)?;
        let value = self.typecheck_expression(&list[1], env, Some(&field), allow_ops)?;
        // VER04y 3.5: the value has exactly the field's type.  `is_assignable_to` would also
        // let a `Nat` into an `Int` field; `set` replaces a field, it does not convert.
        if value != field {
            return Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::TypeMismatch {
                    expected: field.display_name(),
                    actual: value.display_name(),
                },
                span,
            });
        }
        Ok(base)
    }

    /// The v1 built-ins that are **overloaded on `Bits`** (VER04w 3.5), and the ones
    /// section 6 refuses by name, once the first operand is known to be `Bits<n>`.
    ///
    /// ```text
    ///   bit_and bit_or bit_xor (a, b)   same N                -> Bits<N>
    ///   bit_not(a)                                            -> Bits<N>
    ///   shl shr sar (a, n)              n: integer literal    -> Bits<N>
    ///   bit(a, i)                       i: integer literal    -> Bool
    ///   to_nat(a)                                             -> Nat
    ///
    ///   div rem div_trunc rem_trunc     W0301 "division on Bits ..."
    ///   rotl rotr popcount clz ctz      W0301 "<name> on Bits ..."
    ///   shl shr sar (a, b: Bits)        W0301 "shift by a Bits amount ..."
    /// ```
    fn typecheck_bits_overload(
        &mut self,
        name: &str,
        width: u32,
        list: &[Expression<'a>],
        env: &HashMap<String, Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        let a_ty = Type::Bits(width);
        match name {
            "div" | "rem" | "div_trunc" | "rem_trunc" => Err(bits_w0301(MSG_DIV, span)),
            "rotl" | "rotr" | "popcount" | "clz" | "ctz" => {
                Err(bits_w0301(excluded_on_bits(name), span))
            }
            "to_nat" => Ok(Type::Nat),
            "bit_not" => Ok(a_ty),
            "bit_and" | "bit_or" | "bit_xor" => {
                let b = self.typecheck_expression(&list[1], env, Some(&a_ty), allow_ops)?;
                if b != a_ty {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: a_ty.display_name(),
                            actual: b.display_name(),
                        },
                        span,
                    });
                }
                Ok(a_ty)
            }
            "shl" | "shr" | "sar" => {
                self.bits_literal_count(&list[1], "shift count", true, env, allow_ops)?;
                Ok(a_ty)
            }
            // "bit": the index is a literal; a `Bits` index is just not a literal.
            // (Every other name the callers route here has been matched above.)
            _ => {
                debug_assert_eq!(name, "bit");
                self.bits_literal_count(&list[1], "bit index", false, env, allow_ops)?;
                Ok(Type::Bool)
            }
        }
    }

    // ── WX-D1 sequence built-ins (VER04k sections 2.2 and 2.4) ──────────────

    /// Type a call to one of the seven D1 sequence built-ins.
    ///
    /// ```text
    ///   Seq = List<T> | Bytes | Bytes<N>     elem(List<T>) = T, elem(Bytes..) = U8
    ///   D(List<T>) = List<T>                 D(Bytes) = D(Bytes<N>) = Bytes
    ///
    ///   take(xs, n)      xs: Seq, n: Int     -> D(Seq)
    ///   drop(xs, n)      xs: Seq, n: Int     -> D(Seq)
    ///   slice(xs, s, n)  xs: Seq, s n: Int   -> D(Seq)
    ///   replicate(x, n)  x: T, n: Int        -> List<T>
    ///   range(n)         n: Int              -> List<Nat>
    ///   to_list(b)       b: Bytes | Bytes<N> -> List<U8>
    ///   to_bytes(xs)     xs: List<U8>        -> Bytes
    /// ```
    ///
    /// Every count is an `Int`, and a `Nat` widens to it as everywhere in v0;
    /// a negative count is legal and means zero at evaluation (section 2.2).
    ///
    /// **Expected types flow inward**, which is what lets an empty list literal
    /// appear as an operand: `[]` has no type of its own (as in v0), so
    ///
    /// ```text
    ///   to_bytes([])                  []  is checked against List<U8>
    ///   replicate([], n) : List<List<U8>>   []  is checked against List<U8>
    ///   take([], n)      : List<U8>         []  is checked against List<U8>
    /// ```
    ///
    /// An unsuffixed integer literal stays an `Int` even where a `U8` is
    /// expected (VER04 section 2: only `Nat` is contextual), so
    /// `to_bytes([0, 1])` is W0301 and is written `to_bytes([0u8, 1u8])`.
    #[allow(clippy::too_many_arguments)]
    fn typecheck_wxd_d1(
        &mut self,
        name: &str,
        widths: &[Width<'a>],
        args: Option<&[Expression<'a>]>,
        env: &HashMap<String, Type>,
        expected: Option<&Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        let mismatch = |expected: &str, actual: String| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::TypeMismatch {
                expected: expected.to_string(),
                actual,
            },
            span,
        };
        let arity_error = |expected: usize, actual: usize| CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::ArityMismatch { expected, actual },
            span,
        };
        // No D1 form takes a static argument (`take<U8>(..)` is an error).
        if !widths.is_empty() {
            return Err(arity_error(0, widths.len()));
        }
        let arity = match name {
            "range" | "to_list" | "to_bytes" => 1,
            "slice" => 3,
            _ => 2,
        };
        let list = args.ok_or_else(|| arity_error(arity, 0))?;
        if list.len() != arity {
            return Err(arity_error(arity, list.len()));
        }
        match name {
            "take" | "drop" | "slice" => {
                // The result has the sequence's own type for a list, so a
                // List<T> expectation is a hint for the sequence operand.
                // Wildcard audit (slice 3): right for `Bits` (only a list is a hint).
                let hint = match expected {
                    Some(t @ Type::List(_)) => Some(t),
                    _ => None,
                };
                let seq = self.typecheck_expression(&list[0], env, hint, allow_ops)?;
                let result = match seq {
                    Type::List(_) => seq,
                    Type::Bytes | Type::FixedBytes(_) | Type::FixedBytesParam(_) => Type::Bytes,
                    other @ Type::Bool
                    | other @ Type::Int
                    | other @ Type::Nat
                    | other @ Type::U8
                    | other @ Type::U64
                    | other @ Type::U16
                    | other @ Type::U32
                    | other @ Type::I8
                    | other @ Type::I16
                    | other @ Type::I32
                    | other @ Type::I64
                    | other @ Type::Bits(_)
                    | other @ Type::Option(_)
                    | other @ Type::Result(..)
                    | other @ Type::ErrorVariant(_)
                    | other @ Type::Tuple(_)
                    | other @ Type::Adt(_) => {
                        return Err(mismatch(
                            "a sequence (List<T>, Bytes or Bytes<N>)",
                            other.display_name(),
                        ))
                    }
                };
                for count in &list[1..] {
                    self.wxd_count(count, env, allow_ops, span)?;
                }
                Ok(result)
            }
            "replicate" => {
                // Wildcard audit (slice 3): right for `Bits` (only a list is a hint).
                let hint = match expected {
                    Some(Type::List(inner)) => Some(inner.as_ref()),
                    _ => None,
                };
                let elem = self.typecheck_expression(&list[0], env, hint, allow_ops)?;
                self.wxd_count(&list[1], env, allow_ops, span)?;
                Ok(Type::List(Box::new(elem)))
            }
            "range" => {
                self.wxd_count(&list[0], env, allow_ops, span)?;
                Ok(Type::List(Box::new(Type::Nat)))
            }
            "to_list" => {
                let b = self.typecheck_expression(&list[0], env, None, allow_ops)?;
                if !b.is_assignable_to(&Type::Bytes) {
                    return Err(mismatch("Bytes or Bytes<N>", b.display_name()));
                }
                Ok(Type::List(Box::new(Type::U8)))
            }
            // "to_bytes"
            _ => {
                let want = Type::List(Box::new(Type::U8));
                let xs = self.typecheck_expression(&list[0], env, Some(&want), allow_ops)?;
                if xs != want {
                    return Err(mismatch("List<U8>", xs.display_name()));
                }
                Ok(Type::Bytes)
            }
        }
    }

    /// A WX-D count operand: an `Int`, or a `Nat` that widens to one.
    fn wxd_count(
        &mut self,
        e: &Expression<'a>,
        env: &HashMap<String, Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<(), CheckerError> {
        let t = self.typecheck_expression(e, env, Some(&Type::Int), allow_ops)?;
        if t.is_assignable_to(&Type::Int) {
            Ok(())
        } else {
            Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::TypeMismatch {
                    expected: "Int or Nat count".to_string(),
                    actual: t.display_name(),
                },
                span,
            })
        }
    }

    fn instantiate_type(
        &mut self,
        ty: &TypeExpr<'a>,
        static_map: &HashMap<String, u64>,
    ) -> Result<Type, CheckerError> {
        match ty {
            TypeExpr::Bytes {
                width: Some(Width::Named(name)),
                span,
            } => {
                if let Some(n) = static_map.get(*name) {
                    Ok(Type::FixedBytes(*n))
                } else {
                    Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundName(name.to_string()),
                        span: *span,
                    })
                }
            }
            TypeExpr::Tuple { elems, .. } => {
                let mut ts = Vec::with_capacity(elems.len());
                for e in elems {
                    ts.push(self.instantiate_type(e, static_map)?);
                }
                Ok(Type::Tuple(ts))
            }
            TypeExpr::List { inner, .. } => {
                let inner_ty = self.instantiate_type(inner, static_map)?;
                Ok(Type::List(Box::new(inner_ty)))
            }
            TypeExpr::Option { inner, .. } => {
                let inner_ty = self.instantiate_type(inner, static_map)?;
                Ok(Type::Option(Box::new(inner_ty)))
            }
            TypeExpr::Result {
                ok_type,
                err_name,
                span,
            } => {
                let ok_ty = self.instantiate_type(ok_type, static_map)?;
                if !self.errors.contains_key(*err_name) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundType((*err_name).to_string()),
                        span: *span,
                    });
                }
                Ok(Type::Result(Box::new(ok_ty), (*err_name).to_string()))
            }
            TypeExpr::Bytes { .. } | TypeExpr::Named { .. } | TypeExpr::Bits { .. } => {
                self.resolve_type(ty, &[])
            }
        }
    }

    fn typecheck_binary(
        &mut self,
        op: BinaryOp,
        left: &Expression<'a>,
        right: &Expression<'a>,
        env: &HashMap<String, Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul => {
                let l_ty = self.typecheck_expression(left, env, None, allow_ops)?;
                let r_ty = self.typecheck_expression(right, env, Some(&l_ty), allow_ops)?;

                // VER04w 3.5, 4.2 and 6: `+` and `-` on `Bits<N>` wrap modulo 2^N and
                // need the same `N` on both sides; `*` is refused by name; `Bits`
                // mixed with anything else is W0301 (no implicit conversion).
                if matches!(l_ty, Type::Bits(_)) || matches!(r_ty, Type::Bits(_)) {
                    if op == BinaryOp::Mul {
                        return Err(bits_w0301(MSG_MUL, span));
                    }
                    if l_ty == r_ty {
                        return Ok(l_ty);
                    }
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: format!(
                                "Matching Bits operands, got {}",
                                l_ty.display_name()
                            ),
                            actual: r_ty.display_name(),
                        },
                        span,
                    });
                }
                if l_ty.is_assignable_to(&Type::Int) && r_ty.is_assignable_to(&Type::Int) {
                    Ok(Type::Int)
                } else if l_ty == Type::U8 && r_ty == Type::U8 {
                    Ok(Type::U8)
                } else if l_ty == Type::U64 && r_ty == Type::U64 {
                    Ok(Type::U64)
                } else if l_ty.fixed().is_some() && l_ty == r_ty {
                    // WX-B: same fixed-width type on both sides, wrapping.
                    Ok(l_ty)
                } else {
                    Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: format!(
                                "Matching numeric types (Int, U8, U64), got {}",
                                l_ty.display_name()
                            ),
                            actual: r_ty.display_name(),
                        },
                        span,
                    })
                }
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                let l_ty = self.typecheck_expression(left, env, None, allow_ops)?;
                let r_ty = self.typecheck_expression(right, env, Some(&l_ty), allow_ops)?;

                if (l_ty.is_assignable_to(&Type::Int) && r_ty.is_assignable_to(&Type::Int))
                    || (l_ty == Type::U8 && r_ty == Type::U8)
                    || (l_ty == Type::U64 && r_ty == Type::U64)
                    || (l_ty.fixed().is_some() && l_ty == r_ty)
                    // VER04w 3.5: unsigned order on two `Bits` of the same width.
                    || (matches!(l_ty, Type::Bits(_)) && l_ty == r_ty)
                {
                    Ok(Type::Bool)
                } else {
                    Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: format!("Comparable types, got {}", l_ty.display_name()),
                            actual: r_ty.display_name(),
                        },
                        span,
                    })
                }
            }
            BinaryOp::Eq | BinaryOp::NotEq => {
                let l_ty = self.typecheck_expression(left, env, None, allow_ops)?;
                let r_ty = self.typecheck_expression(right, env, Some(&l_ty), allow_ops)?;

                if Type::common_type(&l_ty, &r_ty).is_some() {
                    Ok(Type::Bool)
                } else {
                    Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: format!("Comparable type with {}", l_ty.display_name()),
                            actual: r_ty.display_name(),
                        },
                        span,
                    })
                }
            }
            BinaryOp::And | BinaryOp::Or | BinaryOp::Implies => {
                let l_ty = self.typecheck_expression(left, env, Some(&Type::Bool), allow_ops)?;
                let r_ty = self.typecheck_expression(right, env, Some(&Type::Bool), allow_ops)?;

                if l_ty == Type::Bool && r_ty == Type::Bool {
                    Ok(Type::Bool)
                } else {
                    Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::TypeMismatch {
                            expected: "Bool".to_string(),
                            actual: format!("{}, {}", l_ty.display_name(), r_ty.display_name()),
                        },
                        span,
                    })
                }
            }
        }
    }

    fn check_arm_binder(
        &self,
        binder: &str,
        span: (usize, usize),
        env: &HashMap<String, Type>,
    ) -> Result<(), CheckerError> {
        if env.contains_key(binder)
            || self.models.contains_key(binder)
            || self.operations.contains_key(binder)
            || self.errors.contains_key(binder)
            || self.ctor_index.contains_key(binder)
            || is_reserved_builtin(self.file.version, binder)
        {
            return Err(CheckerError {
                code: DiagnosticCode::W0203,
                kind: CheckerErrorKind::ShadowedBinding(binder.to_string()),
                span,
            });
        }
        Ok(())
    }

    fn typecheck_match(
        &mut self,
        target: &Expression<'a>,
        arms: &[MatchArm<'a>],
        env: &HashMap<String, Type>,
        expected: Option<&Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        if self.file.version == Version::V1 {
            return self.typecheck_match_v1(target, arms, env, expected, allow_ops, span);
        }
        let target_ty = self.typecheck_expression(target, env, None, allow_ops)?;

        match target_ty {
            Type::Option(inner) => {
                let mut has_none = false;
                let mut has_some = false;
                let mut arm_types = Vec::new();

                for arm in arms {
                    match &arm.pattern {
                        Pattern::None => {
                            has_none = true;
                            let arm_ty =
                                self.typecheck_expression(&arm.body, env, expected, allow_ops)?;
                            arm_types.push(arm_ty);
                        }
                        Pattern::Some(pinner) => {
                            let binder = pinner.as_binder().unwrap_or("_");
                            has_some = true;
                            self.check_arm_binder(binder, arm.span, env)?;
                            let mut local_env = env.clone();
                            local_env.insert(binder.to_string(), *inner.clone());
                            let arm_ty = self
                                .typecheck_expression(&arm.body, &local_env, expected, allow_ops)?;
                            arm_types.push(arm_ty);
                        }
                        _ => {
                            return Err(CheckerError {
                                code: DiagnosticCode::W0301,
                                kind: CheckerErrorKind::IncompatibleMatchArms,
                                span: arm.span,
                            });
                        }
                    }
                }

                if !has_none || !has_some {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::NonExhaustiveMatch,
                        span,
                    });
                }

                let mut unified = arm_types[0].clone();
                for at in &arm_types[1..] {
                    unified = Type::common_type(&unified, at).ok_or(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::IncompatibleMatchArms,
                        span,
                    })?;
                }
                Ok(unified)
            }
            Type::Result(ok_inner, err_type_name) => {
                let mut has_ok = false;
                let mut has_err = false;
                let mut arm_types = Vec::new();

                for arm in arms {
                    match &arm.pattern {
                        Pattern::Ok(pinner) => {
                            let binder = pinner.as_binder().unwrap_or("_");
                            has_ok = true;
                            self.check_arm_binder(binder, arm.span, env)?;
                            let mut local_env = env.clone();
                            local_env.insert(binder.to_string(), *ok_inner.clone());
                            let arm_ty = self
                                .typecheck_expression(&arm.body, &local_env, expected, allow_ops)?;
                            arm_types.push(arm_ty);
                        }
                        Pattern::Err(pinner) => {
                            let binder = pinner.as_binder().unwrap_or("_");
                            has_err = true;
                            self.check_arm_binder(binder, arm.span, env)?;
                            let mut local_env = env.clone();
                            local_env.insert(
                                binder.to_string(),
                                Type::ErrorVariant(err_type_name.clone()),
                            );
                            let arm_ty = self
                                .typecheck_expression(&arm.body, &local_env, expected, allow_ops)?;
                            arm_types.push(arm_ty);
                        }
                        _ => {
                            return Err(CheckerError {
                                code: DiagnosticCode::W0301,
                                kind: CheckerErrorKind::IncompatibleMatchArms,
                                span: arm.span,
                            });
                        }
                    }
                }

                if !has_ok || !has_err {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::NonExhaustiveMatch,
                        span,
                    });
                }

                let mut unified = arm_types[0].clone();
                for at in &arm_types[1..] {
                    unified = Type::common_type(&unified, at).ok_or(CheckerError {
                        code: DiagnosticCode::W0301,
                        kind: CheckerErrorKind::IncompatibleMatchArms,
                        span,
                    })?;
                }
                Ok(unified)
            }
            Type::Bool
            | Type::Int
            | Type::Nat
            | Type::U8
            | Type::U64
            | Type::U16
            | Type::U32
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::Bits(_)
            | Type::Bytes
            | Type::FixedBytes(_)
            | Type::FixedBytesParam(_)
            | Type::List(_)
            | Type::ErrorVariant(_)
            | Type::Tuple(_)
            | Type::Adt(_) => Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::TypeMismatch {
                    expected: "Option or Result".to_string(),
                    actual: target_ty.display_name(),
                },
                span,
            }),
        }
    }
}

/// WX-A pattern checking and typing (VER04j sections 4.3 and 4.4).
impl<'a> Checker<'a> {
    /// The abstract shape of `ty` for the usefulness algorithm.  Charged work:
    /// a deliberately explosive family of nested records stops at the budget.
    fn pty_of(&mut self, ty: &Type, span: (usize, usize)) -> Result<PTy, CheckerError> {
        self.charge_work(span)?;
        // A shape is inlined by value, so a diamond of records is exponential
        // in its depth and the usefulness recursion is as deep as the shape is
        // large: cap the expansion (W0602) before either is paid for.
        self.shape_nodes += 1;
        if self.shape_nodes > MAX_SHAPE_NODES {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::WorkBudgetExceeded,
                span,
            });
        }
        self.enter_scope(span, |this| {
            Ok(match ty {
                Type::Bool => PTy::Bool,
                Type::Option(t) => PTy::Option(Box::new(this.pty_of(t, span)?)),
                Type::Result(t, e) => {
                    let n = this.errors.get(e).map_or(0, |(v, _)| v.len());
                    PTy::Result(Box::new(this.pty_of(t, span)?), Box::new(PTy::ErrCases(n)))
                }
                Type::ErrorVariant(e) if !e.contains('.') => {
                    PTy::ErrCases(this.errors.get(e).map_or(0, |(v, _)| v.len()))
                }
                Type::Tuple(ts) => {
                    let mut out = Vec::with_capacity(ts.len());
                    for t in ts {
                        out.push(this.pty_of(t, span)?);
                    }
                    PTy::Tuple(out)
                }
                Type::Adt(name) => {
                    let ctors: Vec<Vec<Type>> = this.adts[name]
                        .ctors
                        .iter()
                        .map(|c| c.fields.iter().map(|(_, t)| t.clone()).collect())
                        .collect();
                    let mut out = Vec::with_capacity(ctors.len());
                    for fields in ctors {
                        let mut fs = Vec::with_capacity(fields.len());
                        for t in &fields {
                            fs.push(this.pty_of(t, span)?);
                        }
                        out.push(fs);
                    }
                    PTy::Data(out)
                }
                Type::Int
                | Type::Nat
                | Type::U8
                | Type::U64
                | Type::U16
                | Type::U32
                | Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::Bits(_)
                | Type::Bytes
                | Type::FixedBytes(_)
                | Type::FixedBytesParam(_)
                | Type::List(_)
                | Type::ErrorVariant(_) => PTy::Opaque,
            })
        })
    }

    /// Check `pattern` against `ty`, collecting its binders, and return the
    /// abstract pattern.  `depth` is 1 at the top of an arm.
    fn check_pattern(
        &mut self,
        pattern: &Pattern<'a>,
        ty: &Type,
        env: &HashMap<String, Type>,
        binds: &mut Vec<(String, Type)>,
        arm_span: (usize, usize),
        depth: usize,
    ) -> Result<Pat, CheckerError> {
        self.charge_work(arm_span)?;
        if depth > MAX_PATTERN_DEPTH {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::DepthBudgetExceeded,
                span: arm_span,
            });
        }
        let mismatch = || CheckerError {
            code: DiagnosticCode::W0301,
            kind: CheckerErrorKind::IncompatibleMatchArms,
            span: arm_span,
        };
        match pattern {
            Pattern::Wild => Ok(Pat::Wild),
            Pattern::Bool(b) => {
                if *ty != Type::Bool {
                    return Err(mismatch());
                }
                Ok(Pat::Ctor(usize::from(*b), vec![]))
            }
            Pattern::None => match ty {
                Type::Option(_) => Ok(Pat::Ctor(0, vec![])),
                Type::Bool
                | Type::Int
                | Type::Nat
                | Type::U8
                | Type::U64
                | Type::U16
                | Type::U32
                | Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::Bits(_)
                | Type::Bytes
                | Type::FixedBytes(_)
                | Type::FixedBytesParam(_)
                | Type::List(_)
                | Type::Result(..)
                | Type::ErrorVariant(_)
                | Type::Tuple(_)
                | Type::Adt(_) => Err(mismatch()),
            },
            Pattern::Some(inner) => match ty {
                Type::Option(t) => {
                    let p = self.check_pattern(inner, t, env, binds, arm_span, depth + 1)?;
                    Ok(Pat::Ctor(1, vec![p]))
                }
                Type::Bool
                | Type::Int
                | Type::Nat
                | Type::U8
                | Type::U64
                | Type::U16
                | Type::U32
                | Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::Bits(_)
                | Type::Bytes
                | Type::FixedBytes(_)
                | Type::FixedBytesParam(_)
                | Type::List(_)
                | Type::Result(..)
                | Type::ErrorVariant(_)
                | Type::Tuple(_)
                | Type::Adt(_) => Err(mismatch()),
            },
            Pattern::Ok(inner) => match ty {
                Type::Result(t, _) => {
                    let p = self.check_pattern(inner, t, env, binds, arm_span, depth + 1)?;
                    Ok(Pat::Ctor(0, vec![p]))
                }
                Type::Bool
                | Type::Int
                | Type::Nat
                | Type::U8
                | Type::U64
                | Type::U16
                | Type::U32
                | Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::Bits(_)
                | Type::Bytes
                | Type::FixedBytes(_)
                | Type::FixedBytesParam(_)
                | Type::List(_)
                | Type::Option(_)
                | Type::ErrorVariant(_)
                | Type::Tuple(_)
                | Type::Adt(_) => Err(mismatch()),
            },
            Pattern::Err(inner) => match ty {
                Type::Result(_, e) => {
                    let et = Type::ErrorVariant(e.clone());
                    let p = self.check_pattern(inner, &et, env, binds, arm_span, depth + 1)?;
                    Ok(Pat::Ctor(1, vec![p]))
                }
                Type::Bool
                | Type::Int
                | Type::Nat
                | Type::U8
                | Type::U64
                | Type::U16
                | Type::U32
                | Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::Bits(_)
                | Type::Bytes
                | Type::FixedBytes(_)
                | Type::FixedBytesParam(_)
                | Type::List(_)
                | Type::Option(_)
                | Type::ErrorVariant(_)
                | Type::Tuple(_)
                | Type::Adt(_) => Err(mismatch()),
            },
            Pattern::Tuple(items) => match ty {
                Type::Tuple(ts) if ts.len() == items.len() => {
                    let mut out = Vec::with_capacity(items.len());
                    for (p, t) in items.iter().zip(ts) {
                        out.push(self.check_pattern(p, t, env, binds, arm_span, depth + 1)?);
                    }
                    Ok(Pat::Ctor(0, out))
                }
                Type::Bool
                | Type::Int
                | Type::Nat
                | Type::U8
                | Type::U64
                | Type::U16
                | Type::U32
                | Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::Bits(_)
                | Type::Bytes
                | Type::FixedBytes(_)
                | Type::FixedBytesParam(_)
                | Type::List(_)
                | Type::Option(_)
                | Type::Result(..)
                | Type::ErrorVariant(_)
                | Type::Tuple(_)
                | Type::Adt(_) => Err(mismatch()),
            },
            Pattern::Ctor { name, args } => {
                if name.segments.len() == 2 {
                    // `E.CASE`: a case of the scrutinee's error type.
                    let (en, case) = (name.segments[0], name.segments[1]);
                    let Type::ErrorVariant(want) = ty else {
                        return Err(mismatch());
                    };
                    if want != en || !args.is_empty() {
                        return Err(mismatch());
                    }
                    let (cases, _) = self.errors.get(en).ok_or_else(mismatch)?;
                    let idx = cases.iter().position(|c| c == case).ok_or(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundConstructor(format!("{en}.{case}")),
                        span: arm_span,
                    })?;
                    return Ok(Pat::Ctor(idx, vec![]));
                }
                if name.segments.len() != 1 {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundConstructor(name.segments.join(".")),
                        span: arm_span,
                    });
                }
                let n = name.segments[0];
                if let Some((tname, idx)) = self.ctor_index.get(n).cloned() {
                    if *ty != Type::Adt(tname.clone()) {
                        return Err(mismatch());
                    }
                    let fields: Vec<Type> = self.adts[&tname].ctors[idx]
                        .fields
                        .iter()
                        .map(|(_, t)| t.clone())
                        .collect();
                    if fields.len() != args.len() {
                        return Err(CheckerError {
                            code: DiagnosticCode::W0301,
                            kind: CheckerErrorKind::ArityMismatch {
                                expected: fields.len(),
                                actual: args.len(),
                            },
                            span: arm_span,
                        });
                    }
                    let mut out = Vec::with_capacity(args.len());
                    for (p, t) in args.iter().zip(&fields) {
                        out.push(self.check_pattern(p, t, env, binds, arm_span, depth + 1)?);
                    }
                    return Ok(Pat::Ctor(idx, out));
                }
                if !args.is_empty() {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0202,
                        kind: CheckerErrorKind::UnboundConstructor(n.to_string()),
                        span: arm_span,
                    });
                }
                // Any other NAME is a fresh binder.
                self.check_arm_binder(n, arm_span, env)?;
                if binds.iter().any(|(b, _)| b == n) {
                    return Err(CheckerError {
                        code: DiagnosticCode::W0203,
                        kind: CheckerErrorKind::ShadowedBinding(n.to_string()),
                        span: arm_span,
                    });
                }
                binds.push((n.to_string(), ty.clone()));
                Ok(Pat::Wild)
            }
        }
    }

    /// `match` in a v1 document: nested patterns, the usefulness check for
    /// exhaustiveness and redundancy (W0301), bounded by 256 arms, pattern
    /// depth 8 and the checker's work budget (W0602).
    fn typecheck_match_v1(
        &mut self,
        target: &Expression<'a>,
        arms: &[MatchArm<'a>],
        env: &HashMap<String, Type>,
        expected: Option<&Type>,
        allow_ops: bool,
        span: (usize, usize),
    ) -> Result<Type, CheckerError> {
        if arms.len() > MAX_MATCH_ARMS {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::TooManyArms,
                span,
            });
        }
        let target_ty = self.typecheck_expression(target, env, None, allow_ops)?;
        self.shape_nodes = 0;
        let shape = self.pty_of(&target_ty, span)?;
        let mut rows: Vec<Pat> = Vec::new();
        let mut arm_types: Vec<Type> = Vec::new();
        let mut budget = self.limits.max_work.saturating_sub(self.work_count);
        for arm in arms {
            let mut binds = Vec::new();
            let pat = self.check_pattern(&arm.pattern, &target_ty, env, &mut binds, arm.span, 1)?;
            // Redundancy: this arm must be useful against the arms before it.
            let tys = std::slice::from_ref(&shape);
            let prior: Vec<Vec<Pat>> = rows.iter().map(|p| vec![p.clone()]).collect();
            let useful = patterns::useful(&prior, std::slice::from_ref(&pat), tys, &mut budget)
                .map_err(|_| CheckerError {
                    code: DiagnosticCode::W0602,
                    kind: CheckerErrorKind::WorkBudgetExceeded,
                    span: arm.span,
                })?;
            if !useful {
                return Err(CheckerError {
                    code: DiagnosticCode::W0301,
                    kind: CheckerErrorKind::RedundantArm,
                    span: arm.span,
                });
            }
            rows.push(pat);
            let mut local_env = env.clone();
            for (n, t) in binds {
                local_env.insert(n, t);
            }
            arm_types.push(self.typecheck_expression(&arm.body, &local_env, expected, allow_ops)?);
        }
        let report = patterns::analyze(&rows, &shape, &mut budget).map_err(|_| CheckerError {
            code: DiagnosticCode::W0602,
            kind: CheckerErrorKind::WorkBudgetExceeded,
            span,
        })?;
        if !report.exhaustive {
            return Err(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::NonExhaustiveMatch,
                span,
            });
        }
        let mut unified = arm_types[0].clone();
        for at in &arm_types[1..] {
            unified = Type::common_type(&unified, at).ok_or(CheckerError {
                code: DiagnosticCode::W0301,
                kind: CheckerErrorKind::IncompatibleMatchArms,
                span,
            })?;
        }
        Ok(unified)
    }
}

/// The structural shape of an operation's declared result, as far as the
/// post-state slot rules of VER04k section 4.2 look at it.  It is generic in the
/// component type so that the checker (over [`Type`]) and the evidence generator
/// (over its own binder type) resolve a slot with the one function below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotShape<T> {
    /// Any type that is not a tuple and not a `Result`.
    Plain(T),
    /// A tuple `(C1, ..., Cn)`.
    Tuple(Vec<T>),
    /// `Result<T, E>` for a `T` that is not a tuple.
    ResultPlain(T),
    /// `Result<(C1, ..., Cn), E>`.
    ResultTuple(Vec<T>),
}

/// Where the post-states of an operation's `inout` parameters are in its result
/// (VER04k section 4.2).  `h` is the number of components the host returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostSlot {
    /// `k = 1` and `R = P1`: the whole result; the host returns `()`.
    S1,
    /// `k = 1` and `R = Result<P1, E>`: the `Ok` payload; the host returns `Result<(), E>`.
    S2,
    /// A tuple whose last `k` components are the post-states.
    S3 { h: usize },
    /// `Result` of such a tuple.
    S4 { h: usize },
}

impl PostSlot {
    /// The name the corpus descriptor uses (VER04k section 4.9).
    pub fn name(self) -> &'static str {
        match self {
            PostSlot::S1 => "S1",
            PostSlot::S2 => "S2",
            PostSlot::S3 { .. } => "S3",
            PostSlot::S4 { .. } => "S4",
        }
    }
}

/// The first of the rules S1 to S4 that matches, by exact equality of component
/// types, or `None`.  The rules are tried in the order of the specification
/// (S1 first); a post-state is only ever reached by projection, never through
/// an `Option`, a `List` or a user variant, because those shapes have no case.
pub fn resolve_post_slot<T: PartialEq>(posts: &[T], ret: &SlotShape<T>) -> Option<PostSlot> {
    let k = posts.len();
    if k == 0 {
        return None;
    }
    let tail = |cs: &[T]| -> Option<usize> {
        let n = cs.len();
        (n >= 2 && n >= k && cs[n - k..] == *posts).then(|| n - k)
    };
    match ret {
        SlotShape::Plain(t) if k == 1 && *t == posts[0] => Some(PostSlot::S1),
        SlotShape::ResultPlain(t) if k == 1 && *t == posts[0] => Some(PostSlot::S2),
        SlotShape::Tuple(cs) => tail(cs).map(|h| PostSlot::S3 { h }),
        SlotShape::ResultTuple(cs) => tail(cs).map(|h| PostSlot::S4 { h }),
        _ => None,
    }
}

/// The [`SlotShape`] of a checked result type.
pub fn slot_shape(ret: &Type) -> SlotShape<Type> {
    match ret {
        Type::Tuple(cs) => SlotShape::Tuple(cs.clone()),
        Type::Result(ok, _) => match &**ok {
            Type::Tuple(cs) => SlotShape::ResultTuple(cs.clone()),
            other @ Type::Bool
            | other @ Type::Int
            | other @ Type::Nat
            | other @ Type::U8
            | other @ Type::U64
            | other @ Type::U16
            | other @ Type::U32
            | other @ Type::I8
            | other @ Type::I16
            | other @ Type::I32
            | other @ Type::I64
            | other @ Type::Bits(_)
            | other @ Type::Bytes
            | other @ Type::FixedBytes(_)
            | other @ Type::FixedBytesParam(_)
            | other @ Type::List(_)
            | other @ Type::Option(_)
            | other @ Type::Result(..)
            | other @ Type::ErrorVariant(_)
            | other @ Type::Adt(_) => SlotShape::ResultPlain(other.clone()),
        },
        other @ Type::Bool
        | other @ Type::Int
        | other @ Type::Nat
        | other @ Type::U8
        | other @ Type::U64
        | other @ Type::U16
        | other @ Type::U32
        | other @ Type::I8
        | other @ Type::I16
        | other @ Type::I32
        | other @ Type::I64
        | other @ Type::Bits(_)
        | other @ Type::Bytes
        | other @ Type::FixedBytes(_)
        | other @ Type::FixedBytesParam(_)
        | other @ Type::List(_)
        | other @ Type::Option(_)
        | other @ Type::ErrorVariant(_)
        | other @ Type::Adt(_) => SlotShape::Plain(other.clone()),
    }
}

/// Why an `ensures` row is not allowed (VER04k section 4.2, W0713): it calls an
/// operation or contains a quantifier.  `None` when it is fine.
fn ensures_row_violation(row: &Expression<'_>, ops: &HashSet<&str>) -> Option<&'static str> {
    match row {
        Expression::Quantified { .. } => Some("contain a quantifier"),
        Expression::Reference { name, args, .. } => {
            if args.is_some() && name.segments.len() == 1 && ops.contains(name.segments[0]) {
                return Some("call an operation");
            }
            args.iter()
                .flatten()
                .find_map(|a| ensures_row_violation(a, ops))
        }
        Expression::Binary { left, right, .. } => {
            ensures_row_violation(left, ops).or_else(|| ensures_row_violation(right, ops))
        }
        Expression::Unary { operand, .. } => ensures_row_violation(operand, ops),
        Expression::Grouped { inner, .. } => ensures_row_violation(inner, ops),
        Expression::Project { base, .. } => ensures_row_violation(base, ops),
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => ensures_row_violation(condition, ops)
            .or_else(|| ensures_row_violation(then_branch, ops))
            .or_else(|| ensures_row_violation(else_branch, ops)),
        Expression::Match { target, arms, .. } => {
            ensures_row_violation(target, ops).or_else(|| {
                arms.iter()
                    .find_map(|a| ensures_row_violation(&a.body, ops))
            })
        }
        Expression::List { elements, .. } | Expression::Tuple { elements, .. } => {
            elements.iter().find_map(|e| ensures_row_violation(e, ops))
        }
        Expression::Literal { .. } => None,
    }
}

fn body_span(expr: &Expression<'_>) -> (usize, usize) {
    match expr {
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

/// Does a type mention a symbolic width (`Bytes<n>`) anywhere?  A TFV row has
/// no way to carry one, so a `vectors` column may not (W0710).
fn has_symbolic_width(t: &TypeExpr<'_>) -> bool {
    match t {
        TypeExpr::Bytes { width, .. } => matches!(width, Some(Width::Named(_))),
        TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => has_symbolic_width(inner),
        TypeExpr::Result { ok_type, .. } => has_symbolic_width(ok_type),
        TypeExpr::Tuple { elems, .. } => elems.iter().any(has_symbolic_width),
        TypeExpr::Named { .. } | TypeExpr::Bits { .. } => false,
    }
}

// ── Pass 0 (v1): the identifier cap (VER04k section 9.1, E20) ─────────────
//
// Every identifier of a v1 document is at most `MAX_IDENTIFIER_BYTES` (128)
// bytes.  Why a cap, when the data meter already charges the names a value
// stores (E20)?  Because a name is copied into more places than values: into
// diagnostics, into generated evidence source, into every lane's corpus.  The
// cap is defence in depth, and the same 128 bytes the binding parser allows a
// path segment, so a name that a binding can splice is a name a document can
// declare.
//
// The pass visits *every* identifier the parser kept, declared or merely
// mentioned, before any other pass looks at the document:
//
// ```text
//   declarations   module, model, alias, error and its cases, op and its static
//                  and ordinary parameters, record, variant, constructor,
//                  field, example, claim, labels, bound and its rows, input,
//                  assumptions, vectors and its columns
//   types          named types, a `Result`'s error name, symbolic widths
//   expressions    every segment of a reference, projection fields, symbolic
//                  widths, quantifier binders
//   patterns       constructor names, arm binders
// ```
//
// So an over-long *reference* is refused before it is resolved, and the
// diagnostic is the same whether or not the name was ever declared.  The walk
// is linear in the size of the tree the parser built (the parser's node and
// depth limits bound both), so it charges no checker work: a document that
// checked before checks with the same work count now.  A v0 document is not
// visited at all; its names stay unbounded, as they always were.

/// Refuse `name` if it is longer than [`MAX_IDENTIFIER_BYTES`].
fn ident_ok(name: &str, span: (usize, usize)) -> Result<(), CheckerError> {
    if name.len() > MAX_IDENTIFIER_BYTES {
        return Err(CheckerError {
            code: DiagnosticCode::W0602,
            kind: CheckerErrorKind::IdentifierTooLong {
                len: name.len(),
                limit: MAX_IDENTIFIER_BYTES,
            },
            span,
        });
    }
    Ok(())
}

/// Every segment of a dotted name (`E.CASE`, `x.f.g`, `op.param`).
fn ident_qname(name: &QualifiedName<'_>) -> Result<(), CheckerError> {
    name.segments
        .iter()
        .try_for_each(|seg| ident_ok(seg, name.span))
}

fn ident_width(width: &Width<'_>, span: (usize, usize)) -> Result<(), CheckerError> {
    match width {
        Width::Named(n) => ident_ok(n, span),
        Width::Literal(_) => Ok(()),
    }
}

fn ident_type(ty: &TypeExpr<'_>) -> Result<(), CheckerError> {
    match ty {
        TypeExpr::Bytes { width, span } => width.as_ref().map_or(Ok(()), |w| ident_width(w, *span)),
        TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => ident_type(inner),
        TypeExpr::Result {
            ok_type,
            err_name,
            span,
        } => {
            ident_ok(err_name, *span)?;
            ident_type(ok_type)
        }
        TypeExpr::Named { name, span } => ident_ok(name, *span),
        TypeExpr::Tuple { elems, .. } => elems.iter().try_for_each(ident_type),
        TypeExpr::Bits { .. } => Ok(()),
    }
}

fn ident_param(p: &crate::parser::Parameter<'_>) -> Result<(), CheckerError> {
    ident_ok(p.name, p.span)?;
    ident_type(&p.param_type)?;
    p.refinement.as_ref().map_or(Ok(()), ident_expr)
}

fn ident_fields(fields: &[FieldDecl<'_>]) -> Result<(), CheckerError> {
    fields.iter().try_for_each(|f| {
        ident_ok(f.name, f.span)?;
        ident_type(&f.ty)
    })
}

/// A pattern's constructor names and binders (a binder is a one-segment
/// `Ctor` without arguments, so both carry the name's own span).
fn ident_pattern(pat: &Pattern<'_>) -> Result<(), CheckerError> {
    match pat {
        Pattern::None | Pattern::Wild | Pattern::Bool(_) => Ok(()),
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => ident_pattern(inner),
        Pattern::Tuple(items) => items.iter().try_for_each(ident_pattern),
        Pattern::Ctor { name, args } => {
            ident_qname(name)?;
            args.iter().try_for_each(ident_pattern)
        }
    }
}

fn ident_expr(expr: &Expression<'_>) -> Result<(), CheckerError> {
    ident_expr_at(expr, 0)
}

/// How deep the identifier pass may recurse before it refuses (W0602).
///
/// The pass is a plain recursion over the tree, so a tree of any depth costs
/// that much stack.  The parser already bounds the trees it builds: every
/// expression it returns is at most its `max_depth` deep (64 by default,
/// ceiling 128), whether built by nesting, by an operator or postfix chain, or
/// by a wrapper such as `=>`, `if`, `match`, `not` or a call (issue #21525).
/// So this cap only matters for a hand-built AST; it is the parser's *ceiling*
/// (128) with room to spare, small enough to be safe in a debug build on a
/// 2 MB stack (about 3 KB a frame there).
const MAX_IDENT_DEPTH: usize = 256;

fn ident_expr_at(expr: &Expression<'_>, depth: usize) -> Result<(), CheckerError> {
    if depth >= MAX_IDENT_DEPTH {
        return Err(CheckerError {
            code: DiagnosticCode::W0602,
            kind: CheckerErrorKind::DepthBudgetExceeded,
            span: body_span(expr),
        });
    }
    let depth = depth + 1;
    let ident_expr = |e: &Expression<'_>| ident_expr_at(e, depth);
    match expr {
        Expression::Quantified { binders, body, .. } => {
            // A binder's refinement is inside this expression, so it is
            // walked at this depth, not restarted at 0 through `ident_param`
            // (which would let nested quantifiers escape the cap).
            binders.iter().try_for_each(|b| {
                ident_ok(b.name, b.span)?;
                ident_type(&b.param_type)?;
                b.refinement.as_ref().map_or(Ok(()), ident_expr)
            })?;
            ident_expr(body)
        }
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            ident_expr(condition)?;
            ident_expr(then_branch)?;
            ident_expr(else_branch)
        }
        Expression::Match { target, arms, .. } => {
            ident_expr(target)?;
            arms.iter().try_for_each(|arm| {
                ident_pattern(&arm.pattern)?;
                ident_expr(&arm.body)
            })
        }
        Expression::Binary { left, right, .. } => {
            ident_expr(left)?;
            ident_expr(right)
        }
        Expression::Unary { operand, .. } => ident_expr(operand),
        Expression::Grouped { inner, .. } => ident_expr(inner),
        Expression::Literal { .. } => Ok(()),
        Expression::List { elements, .. } | Expression::Tuple { elements, .. } => {
            elements.iter().try_for_each(&ident_expr)
        }
        Expression::Reference {
            name,
            widths,
            args,
            span,
        } => {
            ident_qname(name)?;
            widths.iter().try_for_each(|w| ident_width(w, *span))?;
            args.iter().flatten().try_for_each(&ident_expr)
        }
        Expression::Project { base, key, span } => {
            if let ProjKey::Field(f) = key {
                ident_ok(f, *span)?;
            }
            ident_expr(base)
        }
    }
}

/// Pass 0 for a v1 document: refuse the first identifier over the cap.
/// The algorithm profile's restriction over a parsed AST (VER33 section 4).
///
/// ```text
/// op f(...) -> T fresh        W0805   state: the result is a fresh allocation
/// x: inout T                  W0805   state: a mutated parameter
/// vectors / ensures blocks    W0805   effects and state
/// F32 / F64 in a signature    W0804   no float model in the first profile
/// ```
///
/// `measure` and unbounded loops have no AST form (the grammar has none), so
/// they are refused by the guarded parser (W0802, W0803) before an AST exists.
fn check_algorithm_profile(file: &WarrantFile<'_>) -> Result<(), CheckerError> {
    fn refuse(code: DiagnosticCode, what: &str, span: (usize, usize)) -> CheckerError {
        CheckerError {
            code,
            kind: CheckerErrorKind::ProfileRefusal(what.to_string()),
            span,
        }
    }
    fn float_in(t: &TypeExpr<'_>) -> Option<(usize, usize)> {
        match t {
            TypeExpr::Named { name, span } if matches!(*name, "F32" | "F64") => Some(*span),
            TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => float_in(inner),
            TypeExpr::Result { ok_type, .. } => float_in(ok_type),
            TypeExpr::Tuple { elems, .. } => elems.iter().find_map(float_in),
            TypeExpr::Bytes { .. } | TypeExpr::Bits { .. } | TypeExpr::Named { .. } => None,
        }
    }
    let params_ok = |params: &[Parameter<'_>]| -> Result<(), CheckerError> {
        for p in params {
            if p.inout {
                return Err(refuse(DiagnosticCode::W0805, "inout parameter", p.span));
            }
            if let Some(span) = float_in(&p.param_type) {
                return Err(refuse(DiagnosticCode::W0804, "float type", span));
            }
        }
        Ok(())
    };
    for decl in &file.declarations {
        match decl {
            Declaration::Model(m) => {
                params_ok(&m.params)?;
                if let Some(span) = float_in(&m.target_type) {
                    return Err(refuse(DiagnosticCode::W0804, "float type", span));
                }
            }
            Declaration::Op(op) => {
                if op.is_fresh {
                    return Err(refuse(DiagnosticCode::W0805, "fresh operation", op.span));
                }
                params_ok(&op.params)?;
                if let Some(span) = float_in(&op.return_type) {
                    return Err(refuse(DiagnosticCode::W0804, "float type", span));
                }
            }
            Declaration::Vectors(v) => {
                return Err(refuse(DiagnosticCode::W0805, "vectors table", v.span));
            }
            Declaration::Ensures(e) => {
                return Err(refuse(DiagnosticCode::W0805, "ensures block", e.span));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The hardware profile's restrictions over the AST (VER04w 4.3 and 3.6), the
/// checker's own copy of what the guarded parser already refuses, so that a
/// `WarrantFile` built or edited by hand cannot sneak a construct past
/// [`check_hardware`].  Every refusal is W0810.
///
/// ```text
/// op / labels / input / bound / vectors / ensures declarations
/// F32 / F64 anywhere in a type
/// bits to_bits extract zext sext as a model, parameter, quantifier binder,
///   record, variant, constructor, error type, error case or pattern binder
/// ```
fn check_hardware_profile(file: &WarrantFile<'_>) -> Result<(), CheckerError> {
    fn refuse(what: &str, span: (usize, usize)) -> CheckerError {
        CheckerError {
            code: DiagnosticCode::W0810,
            kind: CheckerErrorKind::ProfileRefusal(what.to_string()),
            span,
        }
    }
    // VER04y 2: in `profile machine` (`machine == true`) the two declaration words are
    // reserved too, with their own code (W0814); VER04w 3.6's five are W0810.
    fn name_ok(machine: bool, name: &str, span: (usize, usize)) -> Result<(), CheckerError> {
        if matches!(
            name,
            "bits" | "to_bits" | "extract" | "zext" | "sext" | "set"
        ) {
            return Err(refuse("reserved name", span));
        }
        if machine && matches!(name, "machine" | "refines") {
            return Err(CheckerError {
                code: DiagnosticCode::W0814,
                kind: CheckerErrorKind::ProfileRefusal(
                    "name reserved by the machine profile".to_string(),
                ),
                span,
            });
        }
        Ok(())
    }
    fn float_in(t: &TypeExpr<'_>) -> Option<(usize, usize)> {
        match t {
            TypeExpr::Named { name, span } if matches!(*name, "F32" | "F64") => Some(*span),
            TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => float_in(inner),
            TypeExpr::Result { ok_type, .. } => float_in(ok_type),
            TypeExpr::Tuple { elems, .. } => elems.iter().find_map(float_in),
            TypeExpr::Bytes { .. } | TypeExpr::Bits { .. } | TypeExpr::Named { .. } => None,
        }
    }
    fn ty_ok(t: &TypeExpr<'_>) -> Result<(), CheckerError> {
        match float_in(t) {
            Some(span) => Err(refuse("float type", span)),
            None => Ok(()),
        }
    }
    // How deep the walk may go before it refuses (W0602).  The parser builds a
    // left-associative chain such as `a + a + ... + a` in a loop, so its
    // `max_depth` does not bound the *tree* depth of that chain; only its node
    // limit does (65,536 by default).  The parser now bounds the tree depth of
    // every expression it returns (chains, nesting and wrapper nodes alike:
    // issue #21525), so a parsed expression is never deeper than its
    // `max_depth` (64, ceiling 128), plus at most `MAX_PATTERN_DEPTH` (8)
    // levels of `match` pattern.  A recursive walk over a hand-built AST has no
    // parser behind it, so this cap keeps the pass's stack use bounded
    // regardless.
    // 256 is twice the parser's ceiling, and at about 3 KB a debug frame it
    // is under 1 MB: it fits a 2 MB stack, which the old 4,096 did not.
    //
    //   depth 0 at a declaration's top expression, +1 per expression or
    //   pattern level; refuse when a step would exceed the cap.
    const MAX_WALK_DEPTH: usize = 256;
    fn deeper(depth: usize, span: (usize, usize)) -> Result<usize, CheckerError> {
        if depth >= MAX_WALK_DEPTH {
            return Err(CheckerError {
                code: DiagnosticCode::W0602,
                kind: CheckerErrorKind::DepthBudgetExceeded,
                span,
            });
        }
        Ok(depth + 1)
    }
    fn params_ok(
        machine: bool,
        params: &[Parameter<'_>],
        depth: usize,
    ) -> Result<(), CheckerError> {
        for p in params {
            name_ok(machine, p.name, p.span)?;
            ty_ok(&p.param_type)?;
            if let Some(r) = &p.refinement {
                expr_ok(machine, r, depth)?;
            }
        }
        Ok(())
    }
    fn pattern_ok(
        machine: bool,
        p: &Pattern<'_>,
        span: (usize, usize),
        depth: usize,
    ) -> Result<(), CheckerError> {
        let d = deeper(depth, span)?;
        match p {
            Pattern::None | Pattern::Wild | Pattern::Bool(_) => Ok(()),
            Pattern::Some(q) | Pattern::Ok(q) | Pattern::Err(q) => pattern_ok(machine, q, span, d),
            Pattern::Tuple(qs) => qs.iter().try_for_each(|q| pattern_ok(machine, q, span, d)),
            Pattern::Ctor { name, args } => {
                if let Some(last) = name.segments.last() {
                    name_ok(machine, last, span)?;
                }
                args.iter()
                    .try_for_each(|q| pattern_ok(machine, q, span, d))
            }
        }
    }
    fn expr_ok(machine: bool, e: &Expression<'_>, depth: usize) -> Result<(), CheckerError> {
        let d = deeper(depth, body_span(e))?;
        match e {
            Expression::Quantified { binders, body, .. } => {
                params_ok(machine, binders, d)?;
                expr_ok(machine, body, d)
            }
            Expression::Conditional {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                expr_ok(machine, condition, d)?;
                expr_ok(machine, then_branch, d)?;
                expr_ok(machine, else_branch, d)
            }
            Expression::Match { target, arms, .. } => {
                expr_ok(machine, target, d)?;
                for a in arms {
                    pattern_ok(machine, &a.pattern, a.span, d)?;
                    expr_ok(machine, &a.body, d)?;
                }
                Ok(())
            }
            Expression::Binary { left, right, .. } => {
                expr_ok(machine, left, d)?;
                expr_ok(machine, right, d)
            }
            Expression::Unary { operand, .. } => expr_ok(machine, operand, d),
            Expression::Grouped { inner, .. } => expr_ok(machine, inner, d),
            Expression::Project { base, .. } => expr_ok(machine, base, d),
            Expression::List { elements, .. } | Expression::Tuple { elements, .. } => {
                elements.iter().try_for_each(|x| expr_ok(machine, x, d))
            }
            Expression::Reference { args, .. } => args
                .iter()
                .flat_map(|l| l.iter())
                .try_for_each(|x| expr_ok(machine, x, d)),
            Expression::Literal { .. } => Ok(()),
        }
    }
    let machine = file.profile == Profile::Machine;
    for decl in &file.declarations {
        match decl {
            Declaration::Op(d) => return Err(refuse("op declaration", d.span)),
            Declaration::Labels(d) => return Err(refuse("labels declaration", d.span)),
            Declaration::Input(d) => return Err(refuse("input declaration", d.span)),
            Declaration::Bound(d) => return Err(refuse("bound declaration", d.span)),
            Declaration::Vectors(d) => return Err(refuse("vectors table", d.span)),
            Declaration::Ensures(d) => return Err(refuse("ensures block", d.span)),
            // VER04y 2: the two declarations belong to `profile machine` alone; an AST
            // in another profile that holds one is W0814.  Inside the profile their
            // rows are checked by the machine pass (`checker/machine.rs`).
            Declaration::Machine(d) => {
                if !machine {
                    return Err(machine_decl_refusal(d.span));
                }
                name_ok(machine, d.name, d.span)?;
            }
            Declaration::Refines(d) => {
                if !machine {
                    return Err(machine_decl_refusal(d.span));
                }
                name_ok(machine, d.name, d.span)?;
            }
            Declaration::Model(m) => {
                name_ok(machine, m.name, m.span)?;
                params_ok(machine, &m.params, 0)?;
                ty_ok(&m.target_type)?;
                if let Some(b) = &m.body {
                    expr_ok(machine, b, 0)?;
                }
            }
            Declaration::Error(e) => {
                name_ok(machine, e.name, e.span)?;
                for v in &e.variants {
                    name_ok(machine, v, e.span)?;
                }
            }
            Declaration::Record(r) => {
                name_ok(machine, r.name, r.span)?;
                for f in &r.fields {
                    ty_ok(&f.ty)?;
                }
            }
            Declaration::Variant(v) => {
                name_ok(machine, v.name, v.span)?;
                for c in &v.ctors {
                    name_ok(machine, c.name, c.span)?;
                    for f in &c.fields {
                        ty_ok(&f.ty)?;
                    }
                }
            }
            Declaration::Example(d) => expr_ok(machine, &d.body, 0)?,
            Declaration::Claim(d) => expr_ok(machine, &d.body, 0)?,
            Declaration::Assumptions(AssumptionsDecl::Environment { rows, .. }) => {
                for row in rows {
                    expr_ok(machine, &row.expr, 0)?;
                }
            }
            Declaration::Assumptions(AssumptionsDecl::Platform { .. }) => {}
        }
    }
    Ok(())
}

/// The model, machine and path-segment names a `refines` row mentions, for the
/// 128-byte identifier rule.
fn refines_row_names<'r, 'a>(row: &'r RefinesRow<'a>) -> Box<dyn Iterator<Item = &'a str> + 'r> {
    match row {
        RefinesRow::Impl { name, .. }
        | RefinesRow::Spec { name, .. }
        | RefinesRow::Abs { name, .. }
        | RefinesRow::Inv { name, .. }
        | RefinesRow::Boundary { name, .. }
        | RefinesRow::Ext { name, .. }
        | RefinesRow::Done { name, .. }
        | RefinesRow::Obs { name, .. } => Box::new(std::iter::once(*name)),
        RefinesRow::Steps { .. } => Box::new(std::iter::empty()),
        RefinesRow::Control { paths, .. } => {
            Box::new(paths.iter().flat_map(|p| p.segments.iter().copied()))
        }
    }
}

/// The refusal of a `machine` or `refines` declaration out of its profile (VER04y 2):
/// W0814.  Inside `profile machine` the declarations are checked by the machine pass,
/// so this function is only reached for another profile.
///
/// ```text
/// profile hardware / algorithm / pure    W0814  construct needs `profile machine`
/// ```
fn machine_decl_refusal(span: (usize, usize)) -> CheckerError {
    CheckerError {
        code: DiagnosticCode::W0814,
        kind: CheckerErrorKind::ProfileRefusal("construct needs `profile machine`".to_string()),
        span,
    }
}

fn check_identifier_lengths(file: &WarrantFile<'_>) -> Result<(), CheckerError> {
    ident_ok(file.name, file.span)?;
    for decl in &file.declarations {
        match decl {
            Declaration::Model(m) => {
                ident_ok(m.name, m.span)?;
                m.params.iter().try_for_each(ident_param)?;
                ident_type(&m.target_type)?;
                m.body.as_ref().map_or(Ok(()), ident_expr)?;
            }
            Declaration::Error(e) => {
                ident_ok(e.name, e.span)?;
                e.variants.iter().try_for_each(|v| ident_ok(v, e.span))?;
            }
            Declaration::Op(op) => {
                ident_ok(op.name, op.span)?;
                op.static_params.iter().try_for_each(|sp| {
                    ident_ok(sp.name, sp.span)?;
                    ident_ok(sp.type_name, sp.span)
                })?;
                op.params.iter().try_for_each(ident_param)?;
                ident_type(&op.return_type)?;
            }
            Declaration::Example(e) => {
                ident_ok(e.name, e.span)?;
                ident_expr(&e.body)?;
            }
            Declaration::Claim(c) => {
                ident_ok(c.name, c.span)?;
                ident_expr(&c.body)?;
            }
            Declaration::Assumptions(AssumptionsDecl::Platform { rows, .. }) => {
                rows.iter().try_for_each(ident_qname)?;
            }
            Declaration::Assumptions(AssumptionsDecl::Environment { rows, .. }) => {
                rows.iter().try_for_each(|r| {
                    ident_ok(r.name, r.span)?;
                    ident_expr(&r.expr)
                })?;
            }
            Declaration::Labels(l) => {
                ident_ok(l.name, l.span)?;
                l.rows.iter().try_for_each(|r| ident_qname(&r.name))?;
            }
            Declaration::Input(i) => {
                ident_qname(&i.target)?;
                i.rejections.iter().try_for_each(|r| {
                    ident_expr(&r.condition)?;
                    ident_qname(&r.error_variant)
                })?;
                i.ensures.iter().try_for_each(|n| ident_ok(n, i.span))?;
            }
            Declaration::Bound(b) => {
                ident_ok(b.name, b.span)?;
                b.rows.iter().try_for_each(|r| {
                    ident_ok(r.name, r.span)?;
                    ident_expr(&r.bound)
                })?;
            }
            Declaration::Record(r) => {
                ident_ok(r.name, r.span)?;
                ident_fields(&r.fields)?;
            }
            Declaration::Variant(v) => {
                ident_ok(v.name, v.span)?;
                v.ctors.iter().try_for_each(|c| {
                    ident_ok(c.name, c.span)?;
                    ident_fields(&c.fields)
                })?;
            }
            Declaration::Vectors(v) => {
                ident_ok(v.name, v.span)?;
                v.columns.iter().try_for_each(|c| {
                    ident_ok(c.name, c.span)?;
                    ident_type(&c.ty)
                })?;
                ident_expr(&v.holds)?;
            }
            Declaration::Ensures(e) => {
                ident_ok(e.op, e.span)?;
                e.rows.iter().try_for_each(ident_expr)?;
            }
            Declaration::Machine(m) => {
                ident_ok(m.name, m.span)?;
                m.rows.iter().try_for_each(|r| ident_ok(r.name, r.span))?;
            }
            Declaration::Refines(r) => {
                ident_ok(r.name, r.span)?;
                for row in &r.rows {
                    refines_row_names(row).try_for_each(|n| ident_ok(n, row.span()))?;
                }
            }
        }
    }
    Ok(())
}

fn type_expr_span(ty: &TypeExpr<'_>) -> (usize, usize) {
    match ty {
        TypeExpr::Bytes { span, .. }
        | TypeExpr::List { span, .. }
        | TypeExpr::Option { span, .. }
        | TypeExpr::Result { span, .. }
        | TypeExpr::Tuple { span, .. }
        | TypeExpr::Bits { span, .. }
        | TypeExpr::Named { span, .. } => *span,
    }
}

/// Convenience driver to check an admitted Warrant AST with default limits.
///
/// A `profile hardware` document is refused with W0809 (lane `rust-check`); the
/// hardware lane uses [`check_hardware`].
pub fn check_warrant<'a>(file: &'a WarrantFile<'a>) -> Result<CheckedWarrantModule, CheckerError> {
    check_warrant_with_limits(file, CheckerLimits::default())
}

/// [`check_warrant`] for a caller that is the hardware lane: accepts a
/// `profile hardware` document (VER04w 9.1).  Callers: `warrant-bitblast` and the
/// hardware tests.
///
/// A `Bits<N>` type is typed by the rules of VER04w 3.5 and 4.2 (a bad width is
/// W0811, a width relation is W0301).  A hardware AST whose `version` is not `v1` is
/// W0801, as the parser refuses the header, and a `Bits` type under any other
/// `profile` is W0808.
pub fn check_hardware<'a>(file: &'a WarrantFile<'a>) -> Result<CheckedWarrantModule, CheckerError> {
    Checker::new_hardware(file, CheckerLimits::default()).check()
}

/// [`check_hardware`] with explicit machine limits (VER04y 9): the leaf-bit limits of a
/// state and of an input or output type, and the largest `steps`.  A limit above its
/// ceiling is W0602.
pub fn check_hardware_with_machine_limits<'a>(
    file: &'a WarrantFile<'a>,
    limits: CheckerLimits,
    machine_limits: MachineLimits,
) -> Result<CheckedWarrantModule, CheckerError> {
    Checker::new_hardware(file, limits)
        .with_machine_limits(machine_limits)
        .check()
}

/// Convenience driver to check an admitted Warrant AST with custom limits.
pub fn check_warrant_with_limits<'a>(
    file: &'a WarrantFile<'a>,
    limits: CheckerLimits,
) -> Result<CheckedWarrantModule, CheckerError> {
    Checker::new(file, limits).check()
}
