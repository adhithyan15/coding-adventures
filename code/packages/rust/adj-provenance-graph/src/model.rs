//! # The records: nodes, edges, graphs, values and limits (spec 3 and 5)
//!
//! A provenance graph (PG) is a graph over one document `D`, a byte string.
//! Every node and edge points back into `D` by byte offsets:
//!
//! ```text
//!   n0 Document ──Contains──▶ n1 Sentence ──Contains──▶ n2 Fact(type=troponin_test)
//!                               bytes [0, 38)              bytes [0, 8) "Troponin"
//!
//!   n2 Fact(troponin_test) ──result_of──▶ n3 Quantity(0.04 ng_per_ml)   cue "was"
//! ```
//!
//! ## Why the fields are strings
//!
//! A [`Graph`] here is what the reader *parsed*, before any check ran. Graphs
//! come from LLM arms and teacher models, so they are untrusted: a node may
//! name a kind that does not exist (`"Phrase"`), a polarity outside the enum
//! (`"Inherit"`), or an id that is not an id. The verifier must *report* those
//! as V5 or V3 failures, with the same codes as the Python reference, not lose
//! them in a type conversion. So the parsed record keeps the exact strings,
//! and the vocabulary lives in one place, [`Vocabulary`], which maps names to
//! `adjudication-ir`'s own enums. A graph that passes every check is wrapped in
//! [`crate::verify::Verified`], and only then may it be lowered.
//!
//! ## Spans are `i64`
//!
//! PG-JSON integers are signed 64-bit (the reader refuses anything wider, as
//! the Python reference does since PG-3). Offsets are kept as `i64` exactly as
//! written: a negative or huge offset is a V1 failure, not a parse error. Any
//! arithmetic on two offsets (a span's length) is done in `i128`, so no
//! hostile pair such as `[-2^63, 2^63 - 1]` can overflow.

use std::sync::OnceLock;

use adjudication_ir::{EdgeRelation, Modality, NodeKind, Polarity};

/// A byte span `[start, end)` into the document, exactly as the graph wrote it.
pub type Span = (i64, i64);

/// A parsed value (spec 3.4). Magnitudes stay decimal strings: `"0.040"` is
/// never rounded through a float, and it is a different spelling from `"0.04"`.
///
/// | PG-JSON                                            | `Value`                     |
/// |----------------------------------------------------|-----------------------------|
/// | `{"t":"quantity","mag":"0.04","unit":"ng_per_ml"}` | `Quantity { mag, unit }`    |
/// | `{"t":"date","y":2021,"m":5,"d":3}`                | `Date { y, m, d }`          |
/// | `{"t":"duration","n":"2","unit":"days"}`           | `Duration { n, unit }`      |
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A measured amount with a unit from the unit table.
    Quantity {
        /// The magnitude as the document wrote it (an exact decimal string).
        mag: String,
        /// The canonical unit word, e.g. `ng_per_ml`.
        unit: String,
    },
    /// A calendar date. The fields are integers as written; V7 checks them
    /// against the calendar by re-reading the span.
    Date {
        /// Year.
        y: i64,
        /// Month, 1 to 12 in a valid graph.
        m: i64,
        /// Day of the month.
        d: i64,
    },
    /// A length of time, e.g. "2 days".
    Duration {
        /// The count as a decimal string.
        n: String,
        /// The canonical unit word: `days`, `hours` or `weeks`.
        unit: String,
    },
}

/// One node as parsed. See the module docs for why the fields are strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// `n<k>` in a valid graph.
    pub id: String,
    /// An `adjudication-ir` `NodeKind` name in a valid graph.
    pub kind: String,
    /// A word from the task schema's vocabulary for this kind.
    pub ty: String,
    /// Byte spans into the document.
    pub spans: Vec<Span>,
    /// `Affirmed`, `Denied` or `Uncertain` in a valid graph.
    pub polarity: String,
    /// An IR `Modality` other than `Inherit` in a valid graph.
    pub modality: String,
    /// `extracted`, `structural` or `inferred` in a valid graph.
    pub origin: String,
    /// The parsed value of a `Quantity` or `TimeRef` node.
    pub value: Option<Value>,
    /// The extractor's mean probability, a decimal string in `[0, 1]`.
    pub score: Option<String>,
}

/// One edge as parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    /// `e<k>` in a valid graph.
    pub id: String,
    /// An IR relation name (`Contains`, `Before`, ...) or a task relation.
    pub rel: String,
    /// The source node id (`"from"` in PG-JSON).
    pub from: String,
    /// The target node id (`"to"` in PG-JSON).
    pub to: String,
    /// The bytes that signal the relation.
    pub cue_spans: Vec<Span>,
    /// As for nodes.
    pub polarity: String,
    /// As for nodes.
    pub modality: String,
    /// As for nodes.
    pub origin: String,
}

/// A whole graph as parsed: the document binding plus nodes and edges in the
/// order the input listed them (the writer sorts; the reader does not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    /// Lowercase hex sha256 of the document.
    pub doc_sha256: String,
    /// The document's length in bytes.
    pub doc_len: i64,
    /// Nodes in input order.
    pub nodes: Vec<Node>,
    /// Edges in input order.
    pub edges: Vec<Edge>,
}

/// Caps fixed per task and enforced on untrusted input (V8). The defaults are
/// the Python reference's and suit a VAERS narrative with room to spare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// PG-JSON size in bytes, checked before parsing.
    pub max_bytes: usize,
    /// Bracket nesting; a valid PG needs 5.
    pub max_depth: usize,
    /// Spans per node and cue spans per edge.
    pub max_spans: usize,
    /// Characters (Unicode scalar values) in any string field.
    pub max_str: usize,
    /// Document length in bytes.
    pub max_doc: usize,
    /// Nodes per document (`N_max`).
    pub n_max: usize,
    /// Edges per document (`E_max`).
    pub e_max: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_bytes: 4 << 20,
            max_depth: 6,
            max_spans: 16,
            max_str: 80,
            max_doc: 1 << 20,
            n_max: 20_000,
            e_max: 40_000,
        }
    }
}

// ---------------------------------------------------------------------------
// The shared vocabulary, taken from adjudication-ir
// ---------------------------------------------------------------------------

/// The `adjudication-ir` node kinds a PG may use. This is a *choice* of a
/// subset (a PG has no `Rule` or `Phrase` nodes), not a copy of names: the
/// names come from the IR enum itself (see [`Vocabulary`]).
///
/// `Section` (PG-1.1) is one field of a multi-field document, such as a VAERS
/// report's `LAB_DATA`: `Document → Section → Sentence → mention`. Like a
/// Sentence it is structural. It carries a span (the field's bytes, never its
/// header line) but it is not a mention: V2 does not test its edges for word
/// boundaries, and V9 does not count its bytes as accounted for. (The IR's
/// own `Section` documents its spans as covering meta-text such as headings;
/// a PG Section covers the field's content instead, so that "this mention is
/// in `LAB_DATA`" is the containment test V4 already makes.)
pub const PG_KINDS: [NodeKind; 9] = [
    NodeKind::Document,
    NodeKind::Section,
    NodeKind::Sentence,
    NodeKind::Fact,
    NodeKind::Quantity,
    NodeKind::TimeRef,
    NodeKind::Entity,
    NodeKind::Uncertainty,
    NodeKind::Discarded,
];

/// The IR relations usable as `rel`. Any other `rel` is a task relation
/// (IR: `Refers` plus `metadata["adj.rel"]`) and must be a lowercase word.
pub const PG_RELATIONS: [EdgeRelation; 6] = [
    EdgeRelation::Contains,
    EdgeRelation::Before,
    EdgeRelation::After,
    EdgeRelation::During,
    EdgeRelation::SameAs,
    EdgeRelation::Refers,
];

/// IR polarities a PG may state. `Inherit` is excluded: an edge may not
/// inherit (IR rule) and a PG node states its own polarity.
pub const PG_POLARITIES: [Polarity; 3] =
    [Polarity::Affirmed, Polarity::Denied, Polarity::Uncertain];

/// IR modalities a PG may state (all but `Inherit`).
pub const PG_MODALITIES: [Modality; 7] = [
    Modality::Present,
    Modality::Past,
    Modality::Future,
    Modality::Hypothetical,
    Modality::FamilyHistory,
    Modality::RuledOut,
    Modality::Conditional,
];

/// How a node or edge was made (spec 3.3). This vocabulary is the PG's own;
/// the IR keeps it in `metadata["adj.origin"]`.
pub const ORIGINS: [&str; 3] = ["extracted", "structural", "inferred"];

/// Exhaustive on purpose: if `adjudication-ir` gains a polarity, this match
/// stops compiling and someone must decide whether a PG may use it.
pub fn pg_allows_polarity(p: Polarity) -> bool {
    match p {
        Polarity::Affirmed | Polarity::Denied | Polarity::Uncertain => true,
        Polarity::Inherit => false,
    }
}

/// Exhaustive for the same reason as [`pg_allows_polarity`].
pub fn pg_allows_modality(m: Modality) -> bool {
    match m {
        Modality::Present
        | Modality::Past
        | Modality::Future
        | Modality::Hypothetical
        | Modality::FamilyHistory
        | Modality::RuledOut
        | Modality::Conditional => true,
        Modality::Inherit => false,
    }
}

/// The PG vocabulary as names, built once from the IR enums.
///
/// The name of an IR variant is its Rust identifier (`NodeKind::TimeRef` is
/// `"TimeRef"`), which is also how PG-JSON spells it. A test pins each name,
/// so a rename in `adjudication-ir` cannot silently change PG-JSON.
#[derive(Debug)]
pub struct Vocabulary {
    /// `(name, kind)` for every PG kind.
    pub kinds: Vec<(String, NodeKind)>,
    /// `(name, relation)` for every IR relation a PG may use.
    pub relations: Vec<(String, EdgeRelation)>,
    /// Polarity names.
    pub polarities: Vec<String>,
    /// Modality names.
    pub modalities: Vec<String>,
}

impl Vocabulary {
    /// The process-wide vocabulary (pure data, computed on first use).
    pub fn get() -> &'static Vocabulary {
        static VOCAB: OnceLock<Vocabulary> = OnceLock::new();
        VOCAB.get_or_init(|| Vocabulary {
            kinds: PG_KINDS.iter().map(|k| (format!("{k:?}"), *k)).collect(),
            relations: PG_RELATIONS
                .iter()
                .map(|r| (format!("{r:?}"), r.clone()))
                .collect(),
            polarities: PG_POLARITIES
                .iter()
                .filter(|p| pg_allows_polarity(**p))
                .map(|p| format!("{p:?}"))
                .collect(),
            modalities: PG_MODALITIES
                .iter()
                .filter(|m| pg_allows_modality(**m))
                .map(|m| format!("{m:?}"))
                .collect(),
        })
    }

    /// The IR kind a name denotes, if a PG may use it.
    pub fn kind(&self, name: &str) -> Option<NodeKind> {
        self.kinds.iter().find(|(n, _)| n == name).map(|(_, k)| *k)
    }

    /// The IR relation a name denotes, if it is one of [`PG_RELATIONS`].
    pub fn relation(&self, name: &str) -> Option<&EdgeRelation> {
        self.relations
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, r)| r)
    }

    /// Is `name` an IR relation name (as opposed to a task relation)?
    pub fn is_ir_relation(&self, name: &str) -> bool {
        self.relation(name).is_some()
    }

    /// Is `name` a PG polarity?
    pub fn is_polarity(&self, name: &str) -> bool {
        self.polarities.iter().any(|p| p == name)
    }

    /// Is `name` a PG modality?
    pub fn is_modality(&self, name: &str) -> bool {
        self.modalities.iter().any(|m| m == name)
    }
}

/// Is `name` an origin word?
pub fn is_origin(name: &str) -> bool {
    ORIGINS.contains(&name)
}

/// Kinds of mention: nodes the extractor emits over bytes (V4, V9).
pub fn is_mention_kind(kind: &str) -> bool {
    matches!(
        kind,
        "Fact" | "Quantity" | "TimeRef" | "Entity" | "Uncertainty" | "Discarded"
    )
}

/// Kinds whose spans must sit on word boundaries (V2: fragments are errors).
pub fn is_word_kind(kind: &str) -> bool {
    matches!(kind, "Fact" | "Quantity" | "TimeRef")
}

/// Kinds that carry a parsed value (V7).
pub fn is_value_kind(kind: &str) -> bool {
    matches!(kind, "Quantity" | "TimeRef")
}

// ---------------------------------------------------------------------------
// Small lexical rules shared by the reader, the verifier and lowering
// ---------------------------------------------------------------------------

/// `[a-z][a-z0-9_]{0,63}`: a task type, task relation, unit or Adj-Lang atom.
pub fn is_word(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// `<prefix>(0|[1-9][0-9]{0,6})`: a node id (`n`) or an edge id (`e`).
pub fn is_id(s: &str, prefix: u8) -> bool {
    let b = s.as_bytes();
    if b.len() < 2 || b.len() > 8 || b[0] != prefix {
        return false;
    }
    let digits = &b[1..];
    digits.iter().all(u8::is_ascii_digit) && (digits == b"0" || digits[0] != b'0')
}

/// `(0|[1-9][0-9]{0,11})(\.[0-9]{1,12})?`: an exact decimal magnitude.
pub fn is_decimal(s: &str) -> bool {
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    let ib = int.as_bytes();
    let int_ok = !ib.is_empty()
        && ib.len() <= 12
        && ib.iter().all(u8::is_ascii_digit)
        && (ib == b"0" || ib[0] != b'0');
    let frac_ok = match frac {
        None => true,
        Some(f) => !f.is_empty() && f.len() <= 12 && f.bytes().all(|c| c.is_ascii_digit()),
    };
    int_ok && frac_ok
}

/// `0|1|0\.[0-9]{0,5}[1-9]`: a score, one spelling per value (no trailing zeros).
pub fn is_score(s: &str) -> bool {
    if s == "0" || s == "1" {
        return true;
    }
    match s.strip_prefix("0.") {
        Some(f) => {
            let b = f.as_bytes();
            !b.is_empty()
                && b.len() <= 6
                && b.iter().all(u8::is_ascii_digit)
                && b[b.len() - 1] != b'0'
        }
        None => false,
    }
}

/// `[0-9a-f]{64}`.
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// The number in an id, for the canonical order: everything after the first
/// character, read as ASCII decimal digits (leading zeros allowed, any length).
///
/// It is returned as the digit string without leading zeros, which orders
/// numerically when compared by `(length, bytes)`, so no big-number type is
/// needed for a 79-digit hostile id. `None` means "no number": the graph then
/// has no canonical form and fails V10 (Python: `pg.id_number` raises).
///
/// | id     | key        |
/// |--------|------------|
/// | `n12`  | `"12"`     |
/// | `n05`  | `"5"`      |
/// | `e0`   | `""` (zero)|
/// | `n`    | `None`     |
/// | `n-1`  | `None`     |
pub fn id_number(id: &str) -> Option<IdNumber<'_>> {
    let mut chars = id.chars();
    chars.next()?;
    let digits = chars.as_str();
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(IdNumber(digits.trim_start_matches('0')))
}

/// An id's number as a digit string without leading zeros (see [`id_number`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdNumber<'a>(pub &'a str);

impl Ord for IdNumber<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.cmp(other.0))
    }
}

impl PartialOrd for IdNumber<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// `FamilyHistory` → `family_history`: the Adj-Lang atom for an IR name.
/// An underscore goes before every capital letter except a leading one, then
/// everything is lowercased (Python: `re.sub(r"(?<!^)([A-Z])", r"_\1", s).lower()`).
pub fn snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vocabulary_names_are_the_ir_variant_names() {
        let v = Vocabulary::get();
        let kinds: Vec<&str> = v.kinds.iter().map(|(n, _)| n.as_str()).collect();
        // These are exactly the Python reference's pg.KINDS and IR_RELATIONS,
        // in the same order (PG-1.1 put Section after Document).
        assert_eq!(
            kinds,
            [
                "Document",
                "Section",
                "Sentence",
                "Fact",
                "Quantity",
                "TimeRef",
                "Entity",
                "Uncertainty",
                "Discarded"
            ]
        );
        let rels: Vec<&str> = v.relations.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            rels,
            ["Contains", "Before", "After", "During", "SameAs", "Refers"]
        );
        assert_eq!(v.polarities, ["Affirmed", "Denied", "Uncertain"]);
        assert_eq!(
            v.modalities,
            [
                "Present",
                "Past",
                "Future",
                "Hypothetical",
                "FamilyHistory",
                "RuledOut",
                "Conditional"
            ]
        );
        assert_eq!(v.kind("TimeRef"), Some(NodeKind::TimeRef));
        assert_eq!(v.kind("Phrase"), None); // an IR kind, but not a PG kind
        assert_eq!(v.relation("SameAs"), Some(&EdgeRelation::SameAs));
        assert!(v.is_ir_relation("Contains") && !v.is_ir_relation("result_of"));
        assert!(v.is_polarity("Denied") && !v.is_polarity("Inherit"));
        assert!(v.is_modality("RuledOut") && !v.is_modality("Inherit"));
        assert!(!pg_allows_polarity(Polarity::Inherit) && !pg_allows_modality(Modality::Inherit));
        assert!(is_origin("inferred") && !is_origin("guessed"));
    }

    #[test]
    fn kind_classes() {
        assert!(is_mention_kind("Discarded") && !is_mention_kind("Sentence"));
        assert!(is_word_kind("Quantity") && !is_word_kind("Entity"));
        assert!(is_value_kind("TimeRef") && !is_value_kind("Fact"));
        // A Section is structural, like a Sentence: no class of mention holds it.
        assert!(
            !is_mention_kind("Section") && !is_word_kind("Section") && !is_value_kind("Section")
        );
        assert_eq!(Vocabulary::get().kind("Section"), Some(NodeKind::Section));
    }

    #[test]
    fn lexical_rules() {
        for good in ["a", "chest_pain", "x9", &"a".repeat(64)] {
            assert!(is_word(good), "{good}");
        }
        for bad in ["", "A", "9a", "a-b", "_a", &"a".repeat(65), "é"] {
            assert!(!is_word(bad), "{bad}");
        }
        for good in ["n0", "n7", "n1234567"] {
            assert!(is_id(good, b'n'), "{good}");
        }
        for bad in ["n", "n01", "e1", "n12345678", "n-1", "nx", ""] {
            assert!(!is_id(bad, b'n'), "{bad}");
        }
        for good in ["0", "0.04", "0.040", "123456789012.123456789012", "7"] {
            assert!(is_decimal(good), "{good}");
        }
        for bad in [
            "",
            "01",
            ".5",
            "5.",
            "1e5",
            "-1",
            "1234567890123",
            "0.1234567890123",
            "1.2.3",
            "+1",
        ] {
            assert!(!is_decimal(bad), "{bad}");
        }
        for good in ["0", "1", "0.5", "0.91", "0.000001", "0.123456"] {
            assert!(is_score(good), "{good}");
        }
        for bad in ["0.", "0.910", "1.0", "0.1234567", ".5", "0.0", "2", "0.5a"] {
            assert!(!is_score(bad), "{bad}");
        }
        assert!(
            is_sha256_hex(&"a".repeat(64))
                && !is_sha256_hex(&"A".repeat(64))
                && !is_sha256_hex("ab")
        );
    }

    #[test]
    fn id_numbers_order_numerically() {
        assert_eq!(id_number("n12"), Some(IdNumber("12")));
        assert_eq!(id_number("n05"), Some(IdNumber("5")));
        assert_eq!(id_number("e0"), Some(IdNumber("")));
        assert_eq!(id_number("é7"), Some(IdNumber("7"))); // the first character is skipped, whatever it is
        for bad in ["", "n", "n-1", "n 1", "n1_0", "n\u{665}"] {
            assert_eq!(id_number(bad), None, "{bad}");
        }
        assert!(IdNumber("9") < IdNumber("10"));
        assert!(IdNumber("") < IdNumber("1"));
        assert_eq!(
            IdNumber("5").partial_cmp(&IdNumber("5")),
            Some(std::cmp::Ordering::Equal)
        );
        let huge = "9".repeat(79);
        assert!(IdNumber("1") < IdNumber(&huge));
    }

    #[test]
    fn snake_case() {
        assert_eq!(snake("FamilyHistory"), "family_history");
        assert_eq!(snake("SameAs"), "same_as");
        assert_eq!(snake("Affirmed"), "affirmed");
        assert_eq!(snake("extracted"), "extracted");
    }

    #[test]
    fn default_limits_are_the_python_reference_defaults() {
        let l = Limits::default();
        assert_eq!(
            (
                l.max_bytes,
                l.max_depth,
                l.max_spans,
                l.max_str,
                l.max_doc,
                l.n_max,
                l.e_max
            ),
            (4 << 20, 6, 16, 80, 1 << 20, 20000, 40000)
        );
    }
}
