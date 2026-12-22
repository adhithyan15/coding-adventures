//! # The fail-closed verifier, checks V0 to V10 (spec 4)
//!
//! A graph is rejected, and nothing downstream runs on it, unless every check
//! passes. Graphs from LLM arms and teacher models are untrusted and pass the
//! same checks as the extractor's own.
//!
//! ```text
//!   check  what it proves
//!   -----  ------------------------------------------------------------------
//!   V0     the graph is about *this* document: doc_sha256 and doc_len match D
//!   V1     every span is inside D, non-empty, and on UTF-8 character boundaries
//!   V2     Fact / Quantity / TimeRef spans start and end on word boundaries
//!   V3     ids are unique and every edge endpoint exists
//!   V4     Contains is one tree rooted at the Document; children lie inside parents;
//!          Sections (PG-1.1) are used throughout or not at all and do not overlap
//!   V5     every type, rel, enum and endpoint-type pair is in the task schema
//!   V6     extracted edges cite cue bytes; inferred edges cite none
//!   V7     re-reading each value node's bytes gives its recorded value
//!   V8     limits (size and depth before parsing; counts and lengths): json::read
//!   V9     bytes covered by no mention: *reported*, never a gate
//!   V10    the input is byte-for-byte canonical; its sha256 is the graph's digest
//! ```
//!
//! [`verify`] collects every failure rather than stopping at the first, so a
//! report on a bad graph says everything that is wrong with it. A
//! [`Verified`] value exists only for a graph that passed: its constructor is
//! private to this module, and lowering and comparison accept nothing else,
//! so an unverified graph cannot reach the rulebook by accident.
//!
//! ## Same codes as the Python reference, on every input
//!
//! The Python reference (`pgraph/verify.py`) defines the semantics. This port
//! follows it statement by statement, including its handling of graphs that
//! are wrong in several ways at once: a duplicate node id is looked up as its
//! *first* occurrence, an edge whose endpoint is missing is skipped by V4 and
//! V5, and so on. The PG-3 cross-check runs both on a generated corpus and
//! requires the same set of failure codes for every graph. Messages may differ.
//!
//! Host services: none. The document and the PG-JSON are byte slices, and the
//! value reader and the schema are injected.

use std::collections::{HashMap, HashSet};
use std::fmt;

use coding_adventures_sha256::sha256_hex;

use crate::json;
use crate::model::{
    is_id, is_mention_kind, is_value_kind, is_word_kind, Graph, Limits, Node, Span, Vocabulary,
};
use crate::schema::Schema;
use crate::values::ValueReader;

/// The longest value span V7 will read. The reader's patterns never match more
/// than about 34 bytes, so a longer span cannot be a value, and refusing it
/// first keeps a hostile graph from making V7 decode the whole document once
/// per value node.
pub const MAX_VALUE_SPAN: i128 = 64;

/// One of the eleven checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Check {
    /// The document binding.
    V0,
    /// Spans inside D and on character boundaries.
    V1,
    /// Word boundaries.
    V2,
    /// Ids and endpoints.
    V3,
    /// The Contains tree.
    V4,
    /// Vocabulary, enums and the relation schema.
    V5,
    /// Edge origins against cue spans.
    V6,
    /// Values re-read from their bytes.
    V7,
    /// Limits and well-formedness.
    V8,
    /// Byte accounting (a measure; never a failure).
    V9,
    /// Canonical input.
    V10,
}

impl Check {
    /// The code as the reports spell it: `"V0"` … `"V10"`.
    pub fn code(self) -> &'static str {
        match self {
            Check::V0 => "V0",
            Check::V1 => "V1",
            Check::V2 => "V2",
            Check::V3 => "V3",
            Check::V4 => "V4",
            Check::V5 => "V5",
            Check::V6 => "V6",
            Check::V7 => "V7",
            Check::V8 => "V8",
            Check::V9 => "V9",
            Check::V10 => "V10",
        }
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// One failed check, with a message for people. The code is the contract;
/// the message is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Which check failed.
    pub check: Check,
    /// What was wrong.
    pub message: String,
}

impl Failure {
    /// A failure of `check`.
    pub fn new(check: Check, message: impl Into<String>) -> Self {
        Failure {
            check,
            message: message.into(),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.check, self.message)
    }
}

/// A graph that passed V0 to V10, with its canonical bytes, digest and V9
/// measure. Only [`verify`] makes one.
#[derive(Clone, Debug)]
pub struct Verified {
    graph: Graph,
    canonical: Vec<u8>,
    digest: String,
    unaccounted_bytes: i64,
    schema_name: String,
}

impl Verified {
    /// The graph, in input order (which is canonical order, by V10).
    pub fn graph(&self) -> &Graph {
        &self.graph
    }
    /// The canonical PG-JSON bytes (equal to the input, by V10).
    pub fn canonical(&self) -> &[u8] {
        &self.canonical
    }
    /// The sha256 of the canonical bytes: the graph's digest.
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// V9: bytes of the document covered by no mention.
    pub fn unaccounted_bytes(&self) -> i64 {
        self.unaccounted_bytes
    }
    /// The schema the graph was verified against.
    pub fn schema_name(&self) -> &str {
        &self.schema_name
    }
}

/// The verifier's answer.
#[derive(Clone, Debug)]
pub struct Report {
    /// Every failure, in check order (V0, V3, V1, V2, V5, V4, V6, V7, V10, as
    /// the reference reports them). Empty iff `verified` is `Some`.
    pub failures: Vec<Failure>,
    /// The verified graph, if every check passed.
    pub verified: Option<Verified>,
    /// V9, when the graph parsed and the checks ran.
    pub unaccounted_bytes: Option<i64>,
}

impl Report {
    /// Did every check pass?
    pub fn ok(&self) -> bool {
        self.verified.is_some()
    }

    /// The distinct failed checks, sorted.
    pub fn checks_failed(&self) -> Vec<Check> {
        let mut c: Vec<Check> = self.failures.iter().map(|f| f.check).collect();
        c.sort();
        c.dedup();
        c
    }

    /// A report with one failure that stopped verification early (V8).
    pub fn failed(failure: Failure) -> Report {
        Report {
            failures: vec![failure],
            verified: None,
            unaccounted_bytes: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Byte-level helpers
// ---------------------------------------------------------------------------

/// ASCII letters and digits, and every byte of a non-ASCII character
/// (ADJ109's rule).
pub fn is_word_byte(b: u8) -> bool {
    b >= 0x80 || b.is_ascii_alphanumeric()
}

/// True when offset `i` falls inside a multi-byte UTF-8 character.
fn continuation(doc: &[u8], i: usize) -> bool {
    i < doc.len() && (0x80..=0xBF).contains(&doc[i])
}

/// `[s, e)` as `usize` offsets if `0 <= s < e <= len(doc)` and neither end
/// splits a character (Python: `_span_ok`).
fn span_ok(doc: &[u8], (s, e): Span) -> Option<(usize, usize)> {
    if s < 0 || s >= e || e as u64 > doc.len() as u64 {
        return None;
    }
    let (s, e) = (s as usize, e as usize);
    if continuation(doc, s) || continuation(doc, e) {
        return None;
    }
    Some((s, e))
}

/// A span is whole words when no word continues across either edge:
///
/// ```text
///   doc "chest pain"   span [0, 5) "chest"   -> true
///   doc "chest pain"   span [1, 5) "hest"    -> false (the 'c' before is a word byte)
///   doc "chest pain"   span [6, 9) "pai"     -> false (the 'n' after is a word byte)
/// ```
///
/// The caller guarantees `0 <= s < e <= len(doc)`.
pub fn on_word_boundaries(doc: &[u8], s: usize, e: usize) -> bool {
    let left = s == 0 || !(is_word_byte(doc[s - 1]) && is_word_byte(doc[s]));
    let right = e == doc.len() || !(is_word_byte(doc[e - 1]) && is_word_byte(doc[e]));
    left && right
}

/// Bytes in the union of `spans`: sort, then merge overlaps. O(S log S) in the
/// number of spans, whatever their lengths.
///
/// ```text
///   spans                    union            covered
///   -----------------------  ---------------  -------
///   [0,4) [2,6) [8,9)        [0,6) [8,9)      7
/// ```
///
/// Crate-private: the caller passes only spans already known to lie inside
/// the document (`0 <= s < e <= |D|`). The sum is kept in `i128` anyway, so
/// even arbitrary `i64` spans could not overflow it (a union of `i64`
/// intervals is at most 2^64 bytes); it is then clamped into `i64`.
pub(crate) fn covered_bytes(mut spans: Vec<Span>) -> i64 {
    spans.sort_unstable();
    let (mut total, mut end) = (0i128, i128::from(i64::MIN));
    for (s, e) in spans {
        let (s, e) = (i128::from(s), i128::from(e));
        if s >= end {
            total += (e - s).max(0);
            end = e;
        } else if e > end {
            total += e - end;
            end = e;
        }
    }
    i64::try_from(total).unwrap_or(i64::MAX)
}

/// Does following Contains parents from `nid` end at the Document node?
///
/// Each node's answer is memoised, and a walk stops at the first node already
/// answered, so checking every node costs O(N) in total: a hostile graph with
/// one chain of 20,000 nodes is still one pass. A walk that comes back to a
/// node already on its own path has found a cycle, and the whole path is
/// answered false.
fn reaches_document<'a>(
    nid: &'a str,
    parent: &HashMap<&'a str, &'a str>,
    nodes: &HashMap<&'a str, &'a Node>,
    memo: &mut HashMap<&'a str, bool>,
) -> bool {
    let mut path: Vec<&str> = Vec::new();
    let mut on_path: HashSet<&str> = HashSet::new();
    let mut cur = nid;
    let ok = loop {
        if let Some(ok) = memo.get(cur) {
            break *ok;
        }
        if on_path.contains(cur) {
            break false; // a cycle
        }
        path.push(cur);
        on_path.insert(cur);
        match parent.get(cur) {
            None => break nodes.get(cur).is_some_and(|n| n.kind == "Document"),
            Some(p) => cur = p,
        }
    };
    for p in path {
        memo.insert(p, ok);
    }
    ok
}

/// V4's containment table (PG-1.1 added the Section level): may a node of
/// kind `parent` contain one of kind `child`?
///
/// ```text
///   parent     may contain
///   ---------  -----------------------------------------------------------
///   Document   Section, Sentence, Entity, Discarded
///   Section    Sentence
///   Sentence   Fact, Quantity, TimeRef, Entity, Uncertainty, Discarded
/// ```
pub fn may_contain(parent: &str, child: &str) -> bool {
    match parent {
        "Document" => matches!(child, "Section" | "Sentence" | "Entity" | "Discarded"),
        "Section" => child == "Sentence",
        "Sentence" => is_mention_kind(child),
        _ => false,
    }
}

/// Section spans that overlap a span of another Section (V4, PG-1.1).
///
/// Sections are the fields of one document, so no byte belongs to two of
/// them. Every non-empty span of every Section node is sorted by
/// `(start, end, node index)` and swept once, remembering the furthest end
/// seen so far and the node it belongs to:
///
/// ```text
///   Section spans (sorted)     furthest end so far    found
///   -------------------------  ---------------------  ---------------------
///   n1 [0, 10)                 10 (n1)
///   n4 [12, 30)                30 (n4)                -       (12 >= 10)
///   n7 [25, 40)                40 (n7)                n7 overlaps n4 (25 < 30)
/// ```
///
/// A span starting before that end, on a different node, overlaps it. The
/// sweep finds at least one overlap whenever any exists (the first span, in
/// sorted order, that overlaps an earlier span of another node is always
/// reported), so the V4 verdict is exact; which pairs are named is a matter
/// for the message only. O(S log S) in the number of Section spans. Two spans
/// of the same Section may overlap each other: that is untidy but names no
/// byte twice across fields. Each item is `(i, j, start, end)`: the span
/// `[start, end)` of `nodes[j]` overlaps a span of `nodes[i]`. Node indices,
/// not ids, tell nodes apart, so a duplicated id (V3) cannot hide an overlap.
/// The Python reference (`verify.overlapping_sections`) sweeps the same way
/// and returns the same items.
pub fn overlapping_sections(nodes: &[Node]) -> Vec<(usize, usize, i64, i64)> {
    let mut spans: Vec<(i64, i64, usize)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == "Section")
        .flat_map(|(k, n)| n.spans.iter().map(move |&(s, e)| (s, e, k)))
        .filter(|&(s, e, _)| s < e)
        .collect();
    spans.sort_unstable();
    let mut found = Vec::new();
    let mut furthest: Option<(i64, usize)> = None;
    for (s, e, k) in spans {
        if let Some((end, owner)) = furthest {
            if s < end && k != owner {
                found.push((owner, k, s, e));
            }
            if e <= end {
                continue;
            }
        }
        furthest = Some((e, k));
    }
    found
}

fn inside(child: Span, parent_spans: &[Span]) -> bool {
    parent_spans
        .iter()
        .any(|&(ps, pe)| ps <= child.0 && child.1 <= pe)
}

// ---------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------

/// The most failure messages kept per check. A hostile graph of 20,000 nodes
/// could otherwise fail several checks on every node and make the report
/// tens of thousands of messages long (the PG-3 security review). Past the
/// cap, a check's failures are counted, not stored, and one summary message
/// says how many were dropped:
///
/// ```text
///   V1  node n0: span ...          ┐
///   ...                            │ 64 messages
///   V1  node n63: span ...         ┘
///   V1  ... and 19936 more V1 failures (64 messages are kept per check)
/// ```
///
/// The set of failed checks and the V9 measure stay exact. The Python
/// reference caps the same way, with the same summary text.
pub const MAX_MESSAGES_PER_CHECK: usize = 64;

/// Every check, in code order (`ALL[c as usize] == c`).
const ALL: [Check; 11] = [
    Check::V0,
    Check::V1,
    Check::V2,
    Check::V3,
    Check::V4,
    Check::V5,
    Check::V6,
    Check::V7,
    Check::V8,
    Check::V9,
    Check::V10,
];

/// V0 to V7 and V9 on a parsed graph (Python: `check_graph`). Returns the
/// failures (at most [`MAX_MESSAGES_PER_CHECK`] messages per check, plus a
/// summary message for a check that had more) and the V9 measure.
pub fn check_graph(
    g: &Graph,
    doc: &[u8],
    schema: &Schema,
    reader: &dyn ValueReader,
) -> (Vec<Failure>, i64) {
    let vocab = Vocabulary::get();
    let mut f: Vec<Failure> = Vec::new();
    let mut counts = [0usize; ALL.len()];
    let mut fail = |check: Check, msg: String| {
        let n = &mut counts[check as usize];
        *n += 1;
        if *n <= MAX_MESSAGES_PER_CHECK {
            f.push(Failure::new(check, msg));
        }
    };

    // V0: bound to its document.
    if g.doc_sha256 != sha256_hex(doc) || g.doc_len as u64 != doc.len() as u64 {
        fail(
            Check::V0,
            "doc_sha256 / doc_len do not match the document".into(),
        );
    }

    // V3: ids and endpoints (first, because later checks look nodes up by id).
    // `nodes` maps an id to its *first* node, as the reference's dict does.
    let mut nodes: HashMap<&str, &Node> = HashMap::with_capacity(g.nodes.len());
    for n in &g.nodes {
        if !is_id(&n.id, b'n') {
            fail(Check::V3, format!("bad node id {:?}", n.id));
        } else if nodes.contains_key(n.id.as_str()) {
            fail(Check::V3, format!("duplicate node id {}", n.id));
        } else {
            nodes.insert(&n.id, n);
        }
    }
    let mut edge_ids: HashSet<&str> = HashSet::with_capacity(g.edges.len());
    for e in &g.edges {
        if !is_id(&e.id, b'e') {
            fail(Check::V3, format!("bad edge id {:?}", e.id));
        } else if edge_ids.contains(e.id.as_str()) {
            fail(Check::V3, format!("duplicate edge id {}", e.id));
        }
        edge_ids.insert(&e.id);
        for end in [&e.from, &e.to] {
            if !nodes.contains_key(end.as_str()) {
                fail(
                    Check::V3,
                    format!("edge {}: endpoint {end:?} does not exist", e.id),
                );
            }
        }
    }

    // V1: every span (node spans and cue spans) inside D and on character boundaries.
    for n in &g.nodes {
        for &sp in &n.spans {
            if span_ok(doc, sp).is_none() {
                fail(
                    Check::V1,
                    format!(
                        "node {}: span {sp:?} is outside D, empty or splits a character",
                        n.id
                    ),
                );
            }
        }
    }
    for e in &g.edges {
        for &sp in &e.cue_spans {
            if span_ok(doc, sp).is_none() {
                fail(
                    Check::V1,
                    format!(
                        "edge {}: cue span {sp:?} is outside D, empty or splits a character",
                        e.id
                    ),
                );
            }
        }
    }

    // V2: typed mentions are whole words.
    for n in g.nodes.iter().filter(|n| is_word_kind(&n.kind)) {
        for &sp in &n.spans {
            if let Some((s, e)) = span_ok(doc, sp) {
                if !on_word_boundaries(doc, s, e) {
                    fail(Check::V2, format!("node {}: span {sp:?} cuts a word", n.id));
                }
            }
        }
    }

    // V5: vocabulary, enums and the relation schema. (Skipped only in the
    // test-only negative-control build, which the cross-check must catch.)
    #[cfg(not(feature = "control-skip-v5"))]
    {
        use crate::model::is_origin;
        use std::collections::BTreeMap;
        for n in &g.nodes {
            if vocab.kind(&n.kind).is_none() {
                fail(
                    Check::V5,
                    format!("node {}: kind {:?} is not a PG node kind", n.id, n.kind),
                );
            } else if !schema.allows_type(&n.kind, &n.ty) {
                fail(
                    Check::V5,
                    format!(
                        "node {}: type {:?} is not in {}'s {} vocabulary",
                        n.id,
                        n.ty,
                        schema.name(),
                        n.kind
                    ),
                );
            }
            if !vocab.is_polarity(&n.polarity)
                || !vocab.is_modality(&n.modality)
                || !is_origin(&n.origin)
            {
                fail(
                    Check::V5,
                    format!(
                        "node {}: polarity, modality or origin outside its enum",
                        n.id
                    ),
                );
            }
        }
        for e in &g.edges {
            if !vocab.is_polarity(&e.polarity)
                || !vocab.is_modality(&e.modality)
                || !is_origin(&e.origin)
            {
                fail(
                    Check::V5,
                    format!(
                        "edge {}: polarity, modality or origin outside its enum",
                        e.id
                    ),
                );
            }
            if e.rel == "Contains" {
                continue;
            }
            let (Some(src), Some(dst)) = (nodes.get(e.from.as_str()), nodes.get(e.to.as_str()))
            else {
                continue;
            };
            match schema.relation_pairs(&e.rel) {
                None => fail(
                    Check::V5,
                    format!(
                        "edge {}: relation {:?} is not in {}",
                        e.id,
                        e.rel,
                        schema.name()
                    ),
                ),
                Some(pairs) if !pairs.contains(&(src.ty.clone(), dst.ty.clone())) => fail(
                    Check::V5,
                    format!(
                        "edge {}: {} is not allowed from {} to {}",
                        e.id, e.rel, src.ty, dst.ty
                    ),
                ),
                Some(_) => {}
            }
        }
        // Single-valued groups, in one walk over the edges: the schema's
        // groups are disjoint, so each edge counts towards at most one
        // (group, from-node) pair. The cost is O(E log E) whatever the number
        // of groups (one walk per group would be O(groups × E)). Failures
        // come out by group, then by node id, as the reference reports them.
        let mut count: BTreeMap<(usize, &str), usize> = BTreeMap::new();
        for e in &g.edges {
            if let Some(i) = schema.functional_group(&e.rel) {
                *count.entry((i, e.from.as_str())).or_default() += 1;
            }
        }
        for ((i, nid), c) in count.into_iter().filter(|(_, c)| *c > 1) {
            fail(
                Check::V5,
                // The group is named by index and its first relation, not
                // printed whole: a hostile schema's group may hold 1,024
                // relations, and a message per failing node must stay small.
                format!(
                    "node {nid}: {c} edges from single-valued group {i} ({}, ...)",
                    schema.functional()[i]
                        .iter()
                        .next()
                        .map_or("", String::as_str)
                ),
            );
        }
    }
    #[cfg(feature = "control-skip-v5")]
    let _ = (vocab, schema);

    // V4: the Contains tree.
    let documents = g.nodes.iter().filter(|n| n.kind == "Document").count();
    if documents != 1 {
        fail(
            Check::V4,
            format!("{documents} Document nodes; exactly one is required"),
        );
    }
    let mut parent: HashMap<&str, &str> = HashMap::new();
    for e in g.edges.iter().filter(|e| e.rel == "Contains") {
        let (Some(src), Some(dst)) = (nodes.get(e.from.as_str()), nodes.get(e.to.as_str())) else {
            continue;
        };
        if e.origin != "structural" {
            fail(
                Check::V4,
                format!("edge {}: Contains edges are structural", e.id),
            );
        }
        if parent.contains_key(e.to.as_str()) {
            fail(Check::V4, format!("node {} has two Contains parents", e.to));
            continue;
        }
        parent.insert(&e.to, &e.from);
        if !may_contain(&src.kind, &dst.kind) {
            fail(
                Check::V4,
                format!(
                    "edge {}: a {} cannot contain a {}",
                    e.id, src.kind, dst.kind
                ),
            );
        }
    }
    // Sections throughout or not at all: once a graph has a Section, a
    // Sentence hanging straight off the Document is an error, so every
    // mention of a sectioned graph sits in some Section. (A document-level
    // Entity or Discarded node may not, and nothing here checks that a
    // Section's type names the field its bytes really are: PG-1.2 adds that
    // layout check before any rule may read Section membership.)
    let sectioned = g.nodes.iter().any(|n| n.kind == "Section");
    let mut memo: HashMap<&str, bool> = HashMap::new();
    for n in &g.nodes {
        if n.kind == "Document" {
            if !n.spans.is_empty() {
                fail(
                    Check::V4,
                    format!(
                        "node {}: the Document node has no spans (it is all of D)",
                        n.id
                    ),
                );
            }
            if parent.contains_key(n.id.as_str()) {
                fail(
                    Check::V4,
                    format!("node {}: the Document node has a parent", n.id),
                );
            }
            continue;
        }
        if n.spans.is_empty() && n.kind != "Entity" {
            fail(
                Check::V4,
                format!(
                    "node {}: only Document and synthesized Entity nodes may have no spans",
                    n.id
                ),
            );
        }
        let Some(&pid) = parent.get(n.id.as_str()) else {
            fail(
                Check::V4,
                format!("node {} is not in the Contains tree", n.id),
            );
            continue;
        };
        if !reaches_document(&n.id, &parent, &nodes, &mut memo) {
            fail(
                Check::V4,
                format!(
                    "node {}: its Contains chain does not reach the Document",
                    n.id
                ),
            );
        }
        let p = nodes[pid];
        if n.spans.is_empty() && p.kind != "Document" {
            fail(
                Check::V4,
                format!(
                    "node {}: a span-less node must hang directly off the Document",
                    n.id
                ),
            );
        }
        if sectioned && n.kind == "Sentence" && p.kind == "Document" {
            fail(
                Check::V4,
                format!(
                    "node {}: a Sentence outside every Section, in a document that has Sections",
                    n.id
                ),
            );
        }
        if p.kind != "Document" {
            for &sp in &n.spans {
                if !inside(sp, &p.spans) {
                    fail(
                        Check::V4,
                        format!(
                            "node {}: span {sp:?} is not inside its parent {}",
                            n.id, p.id
                        ),
                    );
                }
            }
        }
    }
    for (i, j, s, e) in overlapping_sections(&g.nodes) {
        fail(
            Check::V4,
            format!(
                "node {}: its span [{s}, {e}) overlaps Section {}",
                g.nodes[j].id, g.nodes[i].id
            ),
        );
    }

    // V6: edge origins against cue spans.
    for e in &g.edges {
        if e.origin == "extracted" && e.cue_spans.is_empty() {
            fail(
                Check::V6,
                format!("edge {}: extracted but cites no cue bytes", e.id),
            );
        }
        if e.origin == "inferred" && !e.cue_spans.is_empty() {
            fail(
                Check::V6,
                format!("edge {}: inferred but cites cue bytes", e.id),
            );
        }
    }

    // V7: values re-read from their bytes.
    for n in &g.nodes {
        if is_value_kind(&n.kind) {
            match (n.spans.as_slice(), &n.value) {
                ([sp], Some(v)) => {
                    if i128::from(sp.1) - i128::from(sp.0) > MAX_VALUE_SPAN {
                        fail(
                            Check::V7,
                            format!(
                                "node {}: a value span is longer than {MAX_VALUE_SPAN} bytes",
                                n.id
                            ),
                        );
                    } else if let Some((s, e)) = span_ok(doc, *sp) {
                        if reader.read_value(&n.kind, &doc[s..e]).as_ref() != Some(v) {
                            fail(
                                Check::V7,
                                format!(
                                    "node {}: re-reading its span does not give its value",
                                    n.id
                                ),
                            );
                        }
                    }
                }
                _ => fail(
                    Check::V7,
                    format!("node {}: a value node has one span and a value", n.id),
                ),
            }
        } else if n.value.is_some() {
            fail(
                Check::V7,
                format!(
                    "node {}: only Quantity and TimeRef nodes carry values",
                    n.id
                ),
            );
        }
    }

    // V9: bytes no mention accounts for (a measure, not a gate).
    let len = doc.len() as i64;
    let spans: Vec<Span> = g
        .nodes
        .iter()
        .filter(|n| is_mention_kind(&n.kind))
        .flat_map(|n| n.spans.iter().copied())
        .filter(|&(s, e)| 0 <= s && s < e && e <= len)
        .collect();
    for (check, n) in ALL.into_iter().zip(counts) {
        if n > MAX_MESSAGES_PER_CHECK {
            f.push(Failure::new(
                check,
                format!(
                    "... and {} more {} failures ({MAX_MESSAGES_PER_CHECK} messages are kept per check)",
                    n - MAX_MESSAGES_PER_CHECK,
                    check.code()
                ),
            ));
        }
    }
    (f, len - covered_bytes(spans))
}

/// Verify PG-JSON bytes `raw` against document `doc` (Python:
/// `verify.verify`). Fail-closed: any failure leaves `verified` as `None`.
pub fn verify(
    raw: &[u8],
    doc: &[u8],
    schema: &Schema,
    limits: &Limits,
    reader: &dyn ValueReader,
) -> Report {
    verify_and_rewrite(raw, doc, schema, limits, reader).0
}

/// [`verify`], plus the canonical writer's output for the parsed graph (valid
/// or not; `None` if it did not parse or has no canonical form). The batch
/// report uses it to show the writer's work on every parseable input without
/// parsing twice. It is a diagnostic: nothing may treat it as a normalised,
/// accepted graph, because V10 refuses non-canonical input rather than
/// normalising it.
pub fn verify_and_rewrite(
    raw: &[u8],
    doc: &[u8],
    schema: &Schema,
    limits: &Limits,
    reader: &dyn ValueReader,
) -> (Report, Option<Vec<u8>>) {
    if doc.len() > limits.max_doc {
        return (
            Report::failed(document_too_big(limits)),
            rewrite(raw, limits),
        );
    }
    let parsed = json::read(raw, limits);
    let rewrite = parsed.as_ref().ok().and_then(json::write);
    let g = match parsed {
        Ok(g) => g,
        Err(failure) => return (Report::failed(failure), rewrite),
    };
    (
        verify_parsed(g, raw, doc, schema, reader, rewrite.clone()),
        rewrite,
    )
}

/// The V8 failure for a document over `limits.max_doc` bytes. Checked
/// before anything else, so a caller that knows only the document's length
/// (the batch protocol, before it decodes any hex) can report it without
/// holding the bytes.
pub fn document_too_big(limits: &Limits) -> Failure {
    Failure::new(Check::V8, format!("document over {} bytes", limits.max_doc))
}

/// The V8 failure for PG-JSON of `len` bytes, over `limits.max_bytes`: the
/// reader's own size check, for a caller that knows only the length.
pub fn graph_too_big(len: usize, limits: &Limits) -> Failure {
    Failure::new(
        Check::V8,
        format!("{len} bytes, over the {} limit", limits.max_bytes),
    )
}

/// The canonical writer's output for `raw`, if it parses and has a
/// canonical form (the diagnostic half of [`verify_and_rewrite`]).
pub fn rewrite(raw: &[u8], limits: &Limits) -> Option<Vec<u8>> {
    json::read(raw, limits).ok().and_then(|g| json::write(&g))
}

fn verify_parsed(
    g: Graph,
    raw: &[u8],
    doc: &[u8],
    schema: &Schema,
    reader: &dyn ValueReader,
    canonical: Option<Vec<u8>>,
) -> Report {
    let (mut failures, unaccounted) = check_graph(&g, doc, schema, reader);
    if canonical.as_deref() != Some(raw) {
        failures.push(Failure::new(
            Check::V10,
            "the input is not the canonical serialization of its graph",
        ));
    }
    match canonical {
        Some(canonical) if failures.is_empty() => {
            let digest = sha256_hex(&canonical);
            Report {
                failures,
                verified: Some(Verified {
                    graph: g,
                    canonical,
                    digest,
                    unaccounted_bytes: unaccounted,
                    schema_name: schema.name().to_string(),
                }),
                unaccounted_bytes: Some(unaccounted),
            }
        }
        _ => Report {
            failures,
            verified: None,
            unaccounted_bytes: Some(unaccounted),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_bytes_merges_overlaps_and_cannot_overflow() {
        assert_eq!(covered_bytes(vec![(0, 4), (2, 6), (8, 9)]), 7);
        assert_eq!(covered_bytes(vec![(0, 10), (2, 6), (1, 3)]), 10);
        assert_eq!(covered_bytes(vec![]), 0);
        // Never passed by check_graph, but still no overflow and no negatives:
        assert_eq!(covered_bytes(vec![(i64::MIN, i64::MAX)]), i64::MAX);
        assert_eq!(covered_bytes(vec![(i64::MIN, 0), (0, i64::MAX)]), i64::MAX);
        assert_eq!(covered_bytes(vec![(5, 2)]), 0);
    }

    #[test]
    fn every_check_is_listed_in_code_order() {
        for (i, c) in ALL.into_iter().enumerate() {
            assert_eq!(c as usize, i);
            assert_eq!(c.code(), format!("V{i}"));
        }
    }
}
