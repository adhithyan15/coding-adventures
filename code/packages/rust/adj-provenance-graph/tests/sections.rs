//! Sections (PG-1.1): `Document → Section → Sentence → mention`.
//!
//! The Python reference's section tests (`pgraph/test_pgraph.py`), ported. The
//! fixture is a short document laid out as ADJ110 5.3 lays out a VAERS
//! report: each free-text field under an ASCII header line, and an empty
//! field kept as its header only (it gets no Section node).
//!
//! ```text
//!   "SYMPTOM_TEXT:\n" "Chest pain began."          → n1 Section(symptom_text) ─▶ n2 Sentence ─▶ n3 Fact
//!   "\n\nLAB_DATA:\n" "Troponin was 0.04 ng/mL."   → n4 Section(lab_data)     ─▶ n5 Sentence ─▶ n6 Fact, n7 Quantity
//!   "\n\nHISTORY:\n"  ""                           → (empty: no node)
//!   "\n\nCUR_ILL:\n"  "None reported." "\n"        → n8 Section(cur_ill)      ─▶ n9 Sentence ─▶ n10 Uncertainty
//! ```
//!
//! Each negative control breaks one rule of the sectioned V4 and, where the
//! break is clean, requires that only its check fires. The strings are short
//! structural test inputs, not training data.

#![cfg(not(feature = "control-skip-v5"))] // the section-type control expects V5

use adj_provenance_graph::json;
use adj_provenance_graph::lower::lower;
use adj_provenance_graph::values::DefaultReader;
use adj_provenance_graph::verify::{
    may_contain, overlapping_sections, verify, MAX_MESSAGES_PER_CHECK,
};
use adj_provenance_graph::{Check, Edge, Graph, Limits, Node, Report, Schema, Span, Value};
use coding_adventures_sha256::sha256_hex;

const DOC: &[u8] = b"SYMPTOM_TEXT:\nChest pain began.\n\nLAB_DATA:\nTroponin was 0.04 ng/mL.\n\nHISTORY:\n\n\nCUR_ILL:\nNone reported.\n";

fn sp(word: &[u8]) -> Span {
    let i = DOC
        .windows(word.len())
        .position(|w| w == word)
        .expect("word in doc");
    (i as i64, (i + word.len()) as i64)
}

fn f1() -> Span {
    sp(b"Chest pain began.")
}
fn f2() -> Span {
    sp(b"Troponin was 0.04 ng/mL.")
}
fn f3() -> Span {
    sp(b"None reported.")
}

const TYPES: &str = r#""Document": ["document"], "Sentence": ["sentence"], "Fact": ["troponin_test", "chest_pain"],
    "Quantity": ["troponin_value"], "Uncertainty": ["untyped"], "Discarded": ["boilerplate"]"#;
const RELS: &str = r#""rels": {"result_of": [["troponin_test", "troponin_value"]]}, "functional": [["result_of"]]"#;

/// The test schema with the four ADJ110 Section types.
fn schema() -> Schema {
    let text = format!(
        r#"{{"name": "tests", "types": {{{TYPES},
        "Section": ["symptom_text", "lab_data", "history", "cur_ill"]}}, {RELS}}}"#
    );
    Schema::from_json(text.as_bytes()).unwrap()
}

/// The same schema without Sections (as ADJ109's has none).
fn flat_schema() -> Schema {
    let text = format!(r#"{{"name": "tests", "types": {{{TYPES}}}, {RELS}}}"#);
    Schema::from_json(text.as_bytes()).unwrap()
}

fn node(id: &str, kind: &str, ty: &str, spans: &[Span]) -> Node {
    let structural = matches!(kind, "Document" | "Section" | "Sentence");
    Node {
        id: id.into(),
        kind: kind.into(),
        ty: ty.into(),
        spans: spans.to_vec(),
        polarity: "Affirmed".into(),
        modality: "Present".into(),
        origin: if structural {
            "structural"
        } else {
            "extracted"
        }
        .into(),
        value: None,
        score: None,
    }
}

fn contains(id: &str, from: &str, to: &str) -> Edge {
    Edge {
        id: id.into(),
        rel: "Contains".into(),
        from: from.into(),
        to: to.into(),
        cue_spans: vec![],
        polarity: "Affirmed".into(),
        modality: "Present".into(),
        origin: "structural".into(),
    }
}

fn base_nodes() -> Vec<Node> {
    let mut n7 = node("n7", "Quantity", "troponin_value", &[sp(b"0.04 ng/mL")]);
    n7.value = Some(Value::Quantity {
        mag: "0.04".into(),
        unit: "ng_per_ml".into(),
    });
    let mut n10 = node("n10", "Uncertainty", "untyped", &[sp(b"None")]);
    n10.polarity = "Uncertain".into();
    vec![
        node("n0", "Document", "document", &[]),
        node("n1", "Section", "symptom_text", &[f1()]),
        node("n2", "Sentence", "sentence", &[f1()]),
        node("n3", "Fact", "chest_pain", &[sp(b"Chest pain")]),
        node("n4", "Section", "lab_data", &[f2()]),
        node("n5", "Sentence", "sentence", &[f2()]),
        node("n6", "Fact", "troponin_test", &[sp(b"Troponin")]),
        n7,
        node("n8", "Section", "cur_ill", &[f3()]),
        node("n9", "Sentence", "sentence", &[f3()]),
        n10,
    ]
}

fn base_edges() -> Vec<Edge> {
    let c = [
        ("n0", "n1"),
        ("n1", "n2"),
        ("n2", "n3"),
        ("n0", "n4"),
        ("n4", "n5"),
        ("n5", "n6"),
        ("n5", "n7"),
        ("n0", "n8"),
        ("n8", "n9"),
        ("n9", "n10"),
    ];
    let mut edges: Vec<Edge> = c
        .iter()
        .enumerate()
        .map(|(i, (a, b))| contains(&format!("e{i}"), a, b))
        .collect();
    let mut result = contains("e10", "n6", "n7");
    result.rel = "result_of".into();
    result.origin = "extracted".into();
    result.cue_spans = vec![sp(b"was")];
    edges.push(result);
    edges
}

fn graph(nodes: Vec<Node>, edges: Vec<Edge>) -> Graph {
    Graph {
        doc_sha256: sha256_hex(DOC),
        doc_len: DOC.len() as i64,
        nodes,
        edges,
    }
}

fn run_with(nodes: Vec<Node>, edges: Vec<Edge>, schema: &Schema) -> Report {
    let raw = json::write(&graph(nodes, edges)).expect("numbered ids");
    verify(&raw, DOC, schema, &Limits::default(), &DefaultReader)
}

fn run(nodes: Vec<Node>, edges: Vec<Edge>) -> Report {
    run_with(nodes, edges, &schema())
}

fn codes(r: &Report) -> Vec<&'static str> {
    r.checks_failed().into_iter().map(Check::code).collect()
}

#[track_caller]
fn assert_only(r: &Report, check: &str) {
    assert!(!r.ok() && r.verified.is_none());
    assert_eq!(codes(r), [check], "{:?}", r.failures);
}

fn swap_node(id: &str, f: impl Fn(&mut Node)) -> Vec<Node> {
    base_nodes()
        .into_iter()
        .map(|mut n| {
            if n.id == id {
                f(&mut n);
            }
            n
        })
        .collect()
}

fn swap_edge(id: &str, f: impl Fn(&mut Edge)) -> Vec<Edge> {
    base_edges()
        .into_iter()
        .map(|mut e| {
            if e.id == id {
                f(&mut e);
            }
            e
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The valid sectioned graph
// ---------------------------------------------------------------------------

#[test]
fn a_sectioned_graph_passes_and_its_headers_are_unaccounted() {
    let r = run(base_nodes(), base_edges());
    assert!(r.ok(), "{:?}", r.failures);
    // V9: a Section is structural, not a mention, so its bytes are not
    // accounted for: the header lines stay in the measure.
    let mut covered = vec![false; DOC.len()];
    for n in base_nodes()
        .iter()
        .filter(|n| !matches!(n.kind.as_str(), "Document" | "Section" | "Sentence"))
    {
        for &(s, e) in &n.spans {
            covered[s as usize..e as usize].fill(true);
        }
    }
    let unaccounted = covered.iter().filter(|c| !**c).count() as i64;
    assert_eq!(r.unaccounted_bytes, Some(unaccounted));
    let headers = b"SYMPTOM_TEXT:\n\n\nLAB_DATA:\n\n\nHISTORY:\n\n\nCUR_ILL:\n\n".len() as i64;
    assert!(unaccounted > headers);
}

#[test]
fn a_section_lowers_as_a_node_and_its_contains_edges() {
    let r = run(base_nodes(), base_edges());
    let lines = lower(r.verified.as_ref().unwrap(), "c0").unwrap();
    for want in [
        "relate node(c0, n4, lab_data, affirmed, present, structural)",
        "relate edge(c0, e3, contains, n0, n4, structural)", // Document -> Section
        "relate edge(c0, e4, contains, n4, n5, structural)", // Section -> Sentence
    ] {
        assert!(lines.iter().any(|l| l == want), "{want}");
    }
    // canonical order is by (start, end, id) as for every node: "Chest pain"
    // ends before its field, and a Section comes before a Sentence over the
    // same bytes by id number
    let text = String::from_utf8(json::write(&graph(base_nodes(), base_edges())).unwrap()).unwrap();
    let at = |id: &str| text.find(&format!(r#""id":"{id}","kind""#)).unwrap();
    assert!(at("n0") < at("n3") && at("n3") < at("n1") && at("n1") < at("n2"));
}

#[test]
fn sections_are_structural_spans_not_mentions() {
    // a field cut at its byte cap may end inside a word: not a V2 failure
    let cut = (f3().0, f3().1 - 3); // "None report"
    let nodes: Vec<Node> = base_nodes()
        .into_iter()
        .map(|mut n| {
            if n.id == "n8" || n.id == "n9" {
                n.spans = vec![cut];
            }
            n
        })
        .collect();
    assert!(run(nodes, base_edges()).ok());
    // an empty Section (no Sentence) is fine
    let nodes = base_nodes()
        .into_iter()
        .filter(|n| n.id != "n9" && n.id != "n10")
        .collect();
    let edges = base_edges()
        .into_iter()
        .filter(|e| e.from != "n9" && e.to != "n9")
        .collect();
    assert!(run(nodes, edges).ok());
    assert_only(
        &run(swap_node("n4", |n| n.spans = vec![]), base_edges()),
        "V4",
    );
    assert_only(
        &run(
            swap_node("n4", |n| {
                n.value = Some(Value::Date {
                    y: 2021,
                    m: 5,
                    d: 3,
                })
            }),
            base_edges(),
        ),
        "V7",
    );
}

#[test]
fn the_containment_table() {
    for (parent, child, ok) in [
        ("Document", "Section", true),
        ("Document", "Sentence", true),
        ("Document", "Entity", true),
        ("Document", "Discarded", true),
        ("Document", "Fact", false),
        ("Section", "Sentence", true),
        ("Section", "Section", false),
        ("Section", "Fact", false),
        ("Section", "Discarded", false),
        ("Sentence", "Fact", true),
        ("Sentence", "Section", false),
        ("Sentence", "Sentence", false),
        ("Fact", "Section", false),
    ] {
        assert_eq!(may_contain(parent, child), ok, "{parent} {child}");
    }
}

// ---------------------------------------------------------------------------
// One negative control per rule
// ---------------------------------------------------------------------------

#[test]
fn v4_a_section_outside_its_document() {
    let orphan = base_edges().into_iter().filter(|e| e.id != "e3").collect();
    assert_only(&run(base_nodes(), orphan), "V4"); // not in the tree
    assert_only(
        &run(base_nodes(), swap_edge("e3", |e| e.from = "n2".into())),
        "V4",
    ); // under a Sentence
    assert_only(
        &run(base_nodes(), swap_edge("e3", |e| e.from = "n3".into())),
        "V4",
    ); // under a mention
    let past = (f3().0, DOC.len() as i64 + 5);
    assert_only(
        &run(swap_node("n8", |n| n.spans = vec![past]), base_edges()),
        "V1",
    );
}

#[test]
fn v4_a_sentence_crossing_two_sections() {
    let across = (f1().0, f2().1);
    assert_only(
        &run(swap_node("n2", |n| n.spans = vec![across]), base_edges()),
        "V4",
    );
    assert_only(
        &run(swap_node("n5", |n| n.spans = vec![across]), base_edges()),
        "V4",
    );
}

#[test]
fn v4_sections_throughout_or_not_at_all() {
    let r = run(base_nodes(), swap_edge("e4", |e| e.from = "n0".into()));
    assert_only(&r, "V4");
    assert!(r
        .failures
        .iter()
        .any(|f| f.message.contains("outside every Section")));
    // the other way round: Sections around some Sentences only
    let mut nodes: Vec<Node> = base_nodes()
        .into_iter()
        .filter(|n| n.kind != "Section")
        .collect();
    nodes.push(node("n1", "Section", "symptom_text", &[f1()]));
    let mut edges: Vec<Edge> = base_edges()
        .into_iter()
        .filter(|e| !matches!(e.id.as_str(), "e0" | "e3" | "e4" | "e7" | "e8"))
        .collect();
    edges.extend([
        contains("e0", "n0", "n1"),
        contains("e4", "n0", "n5"),
        contains("e8", "n0", "n9"),
    ]);
    let r = run(nodes.clone(), edges.clone());
    assert_only(&r, "V4");
    assert_eq!(
        r.failures
            .iter()
            .filter(|f| f.message.contains("outside every Section"))
            .count(),
        2 // n5 and n9
    );
    // with no Section at all, the same Sentences straight off the Document are fine
    let flat: Vec<Node> = nodes.into_iter().filter(|n| n.kind != "Section").collect();
    let mut flat_edges: Vec<Edge> = edges
        .into_iter()
        .filter(|e| e.id != "e0" && e.id != "e1")
        .collect();
    flat_edges.push(contains("e1", "n0", "n2"));
    assert!(run(flat.clone(), flat_edges.clone()).ok());
    assert!(run_with(flat, flat_edges, &flat_schema()).ok());
}

#[test]
fn v4_sections_do_not_overlap() {
    let wide = (f1().0, f2().1);
    assert_only(
        &run(swap_node("n1", |n| n.spans = vec![wide]), base_edges()),
        "V4",
    ); // n1 swallows n4
    assert_only(
        &run(swap_node("n4", |n| n.spans = vec![wide]), base_edges()),
        "V4",
    ); // n4 starts inside n1
    let mut nodes = base_nodes();
    nodes.push(node("n11", "Section", "history", &[f3()])); // two Sections over the same bytes
    let mut edges = base_edges();
    edges.push(contains("e11", "n0", "n11"));
    assert_only(&run(nodes, edges), "V4");
    // touching is not overlapping: [a, b) and [b, c)
    let touching = (f1().0, f2().0);
    assert!(run(swap_node("n1", |n| n.spans = vec![touching]), base_edges()).ok());
}

#[test]
fn v4_a_section_under_a_section() {
    let r = run(base_nodes(), swap_edge("e3", |e| e.from = "n1".into()));
    assert!(codes(&r).contains(&"V4"));
    // nested cleanly inside its parent: still V4
    let mut nodes = base_nodes();
    nodes.push(node("n11", "Section", "history", &[f2()]));
    let mut edges = swap_edge("e4", |e| e.from = "n11".into());
    edges.push(contains("e11", "n4", "n11"));
    let r = run(nodes, edges);
    assert_eq!(codes(&r), ["V4"]);
    assert!(r
        .failures
        .iter()
        .any(|f| f.message.contains("a Section cannot contain a Section")));
    assert_only(
        &run(base_nodes(), swap_edge("e5", |e| e.from = "n4".into())),
        "V4",
    ); // a Section holding a Fact
}

#[test]
fn v5_a_section_type_outside_the_schema() {
    assert_only(
        &run(swap_node("n4", |n| n.ty = "labs".into()), base_edges()),
        "V5",
    );
    assert_only(
        &run(swap_node("n4", |n| n.ty = "sentence".into()), base_edges()),
        "V5",
    ); // another kind's word
    assert_eq!(
        codes(&run_with(base_nodes(), base_edges(), &flat_schema())),
        ["V5"]
    );
}

// ---------------------------------------------------------------------------
// The overlap sweep
// ---------------------------------------------------------------------------

#[test]
fn overlapping_sections_sweep() {
    type Case = (
        Vec<(&'static str, Vec<Span>)>,
        Vec<(usize, usize, i64, i64)>,
    );
    let cases: Vec<Case> = vec![
        (vec![], vec![]),
        (vec![("n1", vec![(0, 10)]), ("n2", vec![(10, 20)])], vec![]), // touching
        (
            vec![("n1", vec![(0, 10)]), ("n2", vec![(5, 20)])],
            vec![(0, 1, 5, 20)],
        ),
        (
            vec![
                ("n1", vec![(0, 30)]),
                ("n2", vec![(5, 10)]),
                ("n3", vec![(12, 14)]),
            ],
            vec![(0, 1, 5, 10), (0, 2, 12, 14)],
        ),
        (vec![("n1", vec![(0, 10), (5, 20)])], vec![]), // one Section's own spans
        (
            vec![("n1", vec![(0, 10), (5, 20)]), ("n2", vec![(15, 16)])],
            vec![(0, 1, 15, 16)],
        ),
        (
            vec![("n1", vec![(0, 10)]), ("n1", vec![(0, 10)])], // a duplicated id is two nodes
            vec![(0, 1, 0, 10)],
        ),
        (vec![("n1", vec![(3, 3)]), ("n2", vec![(2, 4)])], vec![]), // an empty span is skipped
        (
            vec![("n1", vec![(i64::MIN, i64::MAX)]), ("n2", vec![(0, 1)])],
            vec![(0, 1, 0, 1)],
        ),
    ];
    for (sections, found) in cases {
        let mut nodes: Vec<Node> = sections
            .iter()
            .map(|(id, spans)| node(id, "Section", "lab_data", spans))
            .collect();
        nodes.push(node("n9", "Sentence", "sentence", &[(0, 99)])); // other kinds are ignored
        assert_eq!(overlapping_sections(&nodes), found, "{sections:?}");
    }
}

#[test]
fn many_overlapping_sections_cost_one_sort_and_capped_messages() {
    let n = 20_000usize;
    let doc = b"x ".repeat(50_000);
    let mut nodes = vec![node("n0", "Document", "document", &[])];
    let mut edges = Vec::new();
    for i in 1..n {
        nodes.push(node(
            &format!("n{i}"),
            "Section",
            "lab_data",
            &[(0, doc.len() as i64)],
        ));
        edges.push(contains(&format!("e{i}"), "n0", &format!("n{i}")));
    }
    let g = Graph {
        doc_sha256: sha256_hex(&doc),
        doc_len: doc.len() as i64,
        nodes,
        edges,
    };
    let raw = json::write(&g).unwrap();
    let lim = Limits {
        max_bytes: raw.len(),
        ..Limits::default()
    };
    let t = std::time::Instant::now();
    let r = verify(&raw, &doc, &schema(), &lim, &DefaultReader);
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
    assert_eq!(codes(&r), ["V4"]);
    let v4: Vec<_> = r.failures.iter().filter(|f| f.check == Check::V4).collect();
    assert_eq!(v4.len(), MAX_MESSAGES_PER_CHECK + 1);
    assert!(v4[MAX_MESSAGES_PER_CHECK].message.starts_with(&format!(
        "... and {} more V4",
        n - 2 - MAX_MESSAGES_PER_CHECK
    )));
}
