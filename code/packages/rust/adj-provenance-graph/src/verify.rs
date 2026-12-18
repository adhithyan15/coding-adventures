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
//!   V4     Contains is one tree rooted at the Document; children lie inside parents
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

    fn failed(failure: Failure) -> Report {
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
pub fn covered_bytes(mut spans: Vec<Span>) -> i64 {
    spans.sort_unstable();
    let (mut total, mut end) = (0i64, -1i64);
    for (s, e) in spans {
        if s >= end {
            total += e - s;
            end = e;
        } else if e > end {
            total += e - end;
            end = e;
        }
    }
    total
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

fn inside(child: Span, parent_spans: &[Span]) -> bool {
    parent_spans
        .iter()
        .any(|&(ps, pe)| ps <= child.0 && child.1 <= pe)
}

// ---------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------

/// V0 to V7 and V9 on a parsed graph (Python: `check_graph`). Returns the
/// failures and the V9 measure.
pub fn check_graph(
    g: &Graph,
    doc: &[u8],
    schema: &Schema,
    reader: &dyn ValueReader,
) -> (Vec<Failure>, i64) {
    let vocab = Vocabulary::get();
    let mut f: Vec<Failure> = Vec::new();
    let mut fail = |check: Check, msg: String| f.push(Failure::new(check, msg));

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
        for group in schema.functional() {
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for e in g.edges.iter().filter(|e| group.contains(&e.rel)) {
                *count.entry(e.from.as_str()).or_default() += 1;
            }
            for (nid, c) in count.into_iter().filter(|(_, c)| *c > 1) {
                fail(
                    Check::V5,
                    format!("node {nid}: {c} edges from the single-valued group {group:?}"),
                );
            }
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
        let allowed = match src.kind.as_str() {
            "Document" => matches!(dst.kind.as_str(), "Sentence" | "Entity" | "Discarded"),
            "Sentence" => is_mention_kind(&dst.kind),
            _ => false,
        };
        if !allowed {
            fail(
                Check::V4,
                format!(
                    "edge {}: a {} cannot contain a {}",
                    e.id, src.kind, dst.kind
                ),
            );
        }
    }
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
    let parsed = json::read(raw, limits);
    let rewrite = parsed.as_ref().ok().and_then(json::write);
    if doc.len() > limits.max_doc {
        let failure = Failure::new(Check::V8, format!("document over {} bytes", limits.max_doc));
        return (Report::failed(failure), rewrite);
    }
    let g = match parsed {
        Ok(g) => g,
        Err(failure) => return (Report::failed(failure), rewrite),
    };
    (
        verify_parsed(g, raw, doc, schema, reader, rewrite.clone()),
        rewrite,
    )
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
