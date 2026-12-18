//! The Python reference's fixture (`pgraph/test_pgraph.py`), ported: a small
//! myocarditis-shaped graph with every node kind, one negative control per
//! check, the canonical round trip, lowering and comparison.
//!
//! Each negative control breaks one check. Where the break is clean, the test
//! requires that *only* that check fires, which shows the checks are
//! independent. The fixture sentence is a short structural string written for
//! the tests, not training data.

#![cfg(not(feature = "control-skip-v5"))] // these expect V5; see tests/control.rs

use adj_provenance_graph::compare::{compare, compare_decimal, lower_cmp, Cmp, Relation};
use adj_provenance_graph::json::{self, nesting_depth};
use adj_provenance_graph::lower::{atom, cite, lower, lower_rel, lower_value};
use adj_provenance_graph::values::{DefaultReader, ValueReader};
use adj_provenance_graph::verify::{
    check_graph, on_word_boundaries, verify, verify_and_rewrite, MAX_MESSAGES_PER_CHECK,
};
use adj_provenance_graph::{Check, Edge, Graph, Limits, Node, Report, Schema, Span, Value};
use coding_adventures_sha256::sha256_hex;

const DOC: &[u8] =
    b"Troponin was 0.04 ng/mL on 2021-05-03. Chest pain began 2 days later. Sent by fax.";

fn sp_in(doc: &[u8], word: &[u8]) -> Span {
    let i = doc
        .windows(word.len())
        .position(|w| w == word)
        .expect("word in doc");
    (i as i64, (i + word.len()) as i64)
}

fn sp(word: &[u8]) -> Span {
    sp_in(DOC, word)
}

fn schema() -> Schema {
    Schema::from_json(
        br#"{"name": "test",
        "types": {"Document": ["document"], "Sentence": ["sentence"], "Fact": ["troponin_test", "chest_pain"],
                  "Quantity": ["troponin_value"], "TimeRef": ["test_date", "onset_delay"], "Entity": ["patient"],
                  "Uncertainty": ["untyped"], "Discarded": ["boilerplate"]},
        "rels": {"result_of": [["troponin_test", "troponin_value"]], "at_time": [["troponin_test", "test_date"]],
                 "about_subject": [["chest_pain", "patient"], ["troponin_test", "patient"]],
                 "After": [["chest_pain", "onset_delay"]]},
        "functional": [["result_of"]]}"#,
    )
    .unwrap()
}

fn node(id: &str, kind: &str, ty: &str, spans: &[Span]) -> Node {
    Node {
        id: id.into(),
        kind: kind.into(),
        ty: ty.into(),
        spans: spans.to_vec(),
        polarity: "Affirmed".into(),
        modality: "Present".into(),
        origin: "extracted".into(),
        value: None,
        score: None,
    }
}

fn edge(id: &str, rel: &str, from: &str, to: &str, cues: &[Span]) -> Edge {
    Edge {
        id: id.into(),
        rel: rel.into(),
        from: from.into(),
        to: to.into(),
        cue_spans: cues.to_vec(),
        polarity: "Affirmed".into(),
        modality: "Present".into(),
        origin: "extracted".into(),
    }
}

fn structural(mut n: Node) -> Node {
    n.origin = "structural".into();
    n
}

fn s1() -> Span {
    (
        0,
        DOC.windows(2).position(|w| w == b". ").unwrap() as i64 + 1,
    ) // not the "." inside "0.04"
}
fn s2() -> Span {
    (s1().1 + 1, sp(b"later.").1)
}
fn s3() -> Span {
    (s2().1 + 1, DOC.len() as i64)
}

fn q(mag: &str, unit: &str) -> Option<Value> {
    Some(Value::Quantity {
        mag: mag.into(),
        unit: unit.into(),
    })
}

fn base_nodes() -> Vec<Node> {
    let mut n2 = node("n2", "Fact", "troponin_test", &[sp(b"Troponin")]);
    n2.score = Some("0.91".into());
    let mut n3 = node("n3", "Quantity", "troponin_value", &[sp(b"0.04 ng/mL")]);
    n3.value = q("0.04", "ng_per_ml");
    let mut n4 = node("n4", "TimeRef", "test_date", &[sp(b"2021-05-03")]);
    n4.value = Some(Value::Date {
        y: 2021,
        m: 5,
        d: 3,
    });
    let mut n7 = node("n7", "TimeRef", "onset_delay", &[sp(b"2 days")]);
    n7.value = Some(Value::Duration {
        n: "2".into(),
        unit: "days".into(),
    });
    let mut n8 = node("n8", "Entity", "patient", &[]);
    n8.origin = "inferred".into();
    let mut n10 = node("n10", "Uncertainty", "untyped", &[sp(b"began")]);
    n10.polarity = "Uncertain".into();
    vec![
        structural(node("n0", "Document", "document", &[])),
        structural(node("n1", "Sentence", "sentence", &[s1()])),
        n2,
        n3,
        n4,
        structural(node("n5", "Sentence", "sentence", &[s2()])),
        node("n6", "Fact", "chest_pain", &[sp(b"Chest pain")]),
        n7,
        n8,
        structural(node("n9", "Discarded", "boilerplate", &[s3()])),
        n10,
    ]
}

fn base_edges() -> Vec<Edge> {
    let c = [
        ("n0", "n1"),
        ("n1", "n2"),
        ("n1", "n3"),
        ("n1", "n4"),
        ("n0", "n5"),
        ("n5", "n6"),
        ("n5", "n7"),
    ];
    let c2 = [("n0", "n8"), ("n0", "n9"), ("n5", "n10")];
    let mut edges: Vec<Edge> = c
        .iter()
        .chain(c2.iter())
        .enumerate()
        .map(|(i, (a, b))| {
            let mut e = edge(&format!("e{i}"), "Contains", a, b, &[]);
            e.origin = "structural".into();
            e
        })
        .collect();
    let mut about = edge("e13", "about_subject", "n6", "n8", &[]);
    about.origin = "inferred".into();
    edges.extend([
        edge("e10", "result_of", "n2", "n3", &[sp(b"was")]),
        edge("e11", "at_time", "n2", "n4", &[sp(b"on")]),
        edge("e12", "After", "n6", "n7", &[sp(b"later")]),
        about,
    ]);
    edges
}

fn graph_for(doc: &[u8], nodes: Vec<Node>, edges: Vec<Edge>) -> Graph {
    Graph {
        doc_sha256: sha256_hex(doc),
        doc_len: doc.len() as i64,
        nodes,
        edges,
    }
}

fn graph(nodes: Vec<Node>, edges: Vec<Edge>) -> Graph {
    graph_for(DOC, nodes, edges)
}

fn base() -> Graph {
    graph(base_nodes(), base_edges())
}

fn run_doc(g: &Graph, doc: &[u8]) -> Report {
    verify(
        &json::write(g).expect("numbered ids"),
        doc,
        &schema(),
        &Limits::default(),
        &DefaultReader,
    )
}

fn run(g: &Graph) -> Report {
    run_doc(g, DOC)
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
// The valid graph and the canonical form
// ---------------------------------------------------------------------------

#[test]
fn the_fixture_passes_every_check() {
    let r = run(&base());
    assert!(r.ok(), "{:?}", r.failures);
    let v = r.verified.as_ref().unwrap();
    let raw = json::write(&base()).unwrap();
    assert_eq!(v.canonical(), raw.as_slice());
    assert_eq!(v.digest(), sha256_hex(&raw));
    assert_eq!(v.schema_name(), "test");
    // V9: bytes covered by no mention.
    let mut covered = vec![false; DOC.len()];
    for n in base_nodes()
        .iter()
        .filter(|n| n.kind != "Document" && n.kind != "Sentence")
    {
        for (s, e) in &n.spans {
            covered[*s as usize..*e as usize]
                .iter_mut()
                .for_each(|c| *c = true);
        }
    }
    let unaccounted = covered.iter().filter(|c| !**c).count() as i64;
    assert!(unaccounted > 0);
    assert_eq!(v.unaccounted_bytes(), unaccounted);
    assert_eq!(r.unaccounted_bytes, Some(unaccounted));
}

#[test]
fn canonical_form_is_independent_of_build_order() {
    let mut shuffled = base_nodes();
    shuffled.rotate_left(4);
    shuffled.swap(0, 5);
    let mut edges = base_edges();
    edges.reverse();
    let raw = json::write(&graph(shuffled, edges)).unwrap();
    assert_eq!(raw, json::write(&base()).unwrap());
    let text = String::from_utf8(raw).unwrap();
    assert!(text.starts_with(r#"{"doc_len":82,"doc_sha256":""#));
    assert!(text.ends_with(r#"],"pg":1}"#));
    // span-less nodes first; edges in numeric id order (e10 after e9, not after e1)
    let nodes_at = text.find(r#""nodes":[{"id":"n0""#).unwrap();
    assert!(
        text[nodes_at..].find(r#""id":"n8""#).unwrap()
            < text[nodes_at..].find(r#""id":"n1""#).unwrap()
    );
    assert!(text.find(r#""id":"e9""#).unwrap() < text.find(r#""id":"e10""#).unwrap());
    assert!(text.contains(r#"{"id":"n2","kind":"Fact","modality":"Present","origin":"extracted","polarity":"Affirmed","score":"0.91","spans":[[0,8]],"type":"troponin_test"}"#));
    assert!(text.contains(r#""value":{"mag":"0.04","t":"quantity","unit":"ng_per_ml"}"#));
    assert!(text.contains(r#""value":{"d":3,"m":5,"t":"date","y":2021}"#));
    assert!(text.contains(r#""value":{"n":"2","t":"duration","unit":"days"}"#));
}

#[test]
fn round_trip_is_exact() {
    let raw = json::write(&base()).unwrap();
    let back = json::read(&raw, &Limits::default()).unwrap();
    assert_eq!(json::write(&back).unwrap(), raw);
    let mut sorted = base_nodes();
    sorted.sort_by_key(|n| {
        let (s, e) = n.spans.first().copied().unwrap_or((-1, -1));
        (s, e, n.id[1..].parse::<u32>().unwrap())
    });
    assert_eq!(back.nodes, sorted);
}

#[test]
fn no_document_text_in_pg_json() {
    let raw = json::write(&base()).unwrap();
    for word in [&b"Troponin"[..], b"Chest", b"fax", b"ng/mL"] {
        assert!(!raw.windows(word.len()).any(|w| w == word));
    }
}

// ---------------------------------------------------------------------------
// One negative control per check
// ---------------------------------------------------------------------------

#[test]
fn v0_wrong_document() {
    let mut g = base();
    g.doc_sha256 = "0".repeat(64);
    assert_only(&run(&g), "V0");
    let mut g = base();
    g.doc_len += 1;
    assert_only(&run(&g), "V0");
    let other: Vec<u8> = String::from_utf8_lossy(DOC)
        .replace("fax", "fix")
        .into_bytes();
    assert!(codes(&run_doc(&base(), &other)).contains(&"V0"));
}

#[test]
fn v1_spans_inside_d_and_on_character_boundaries() {
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e10", |e| e.cue_spans = vec![(5, 5)]),
        )),
        "V1",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e10", |e| e.cue_spans = vec![(80, 999)]),
        )),
        "V1",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e10", |e| e.cue_spans = vec![(9, 5)]),
        )),
        "V1",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e10", |e| e.cue_spans = vec![(-1, 5)]),
        )),
        "V1",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e10", |e| e.cue_spans = vec![(i64::MIN, i64::MAX)]),
        )),
        "V1",
    );
    let doc = "Fièvre was high.".as_bytes(); // 'è' is two bytes: offsets 2 and 3
    let nodes = |end: i64| {
        vec![
            structural(node("n0", "Document", "document", &[])),
            structural(node("n1", "Sentence", "sentence", &[(0, doc.len() as i64)])),
            node("n2", "Discarded", "boilerplate", &[(0, end)]),
        ]
    };
    let edges = || {
        let mut a = edge("e0", "Contains", "n0", "n1", &[]);
        let mut b = edge("e1", "Contains", "n1", "n2", &[]);
        a.origin = "structural".into();
        b.origin = "structural".into();
        vec![a, b]
    };
    assert_only(&run_doc(&graph_for(doc, nodes(3), edges()), doc), "V1"); // ends inside 'è'
    assert!(run_doc(&graph_for(doc, nodes(4), edges()), doc).ok()); // the whole 'è': fine
}

#[test]
fn v2_fragments_are_errors() {
    assert_only(
        &run(&graph(
            swap_node("n2", |n| n.spans = vec![(1, 5)]),
            base_edges(),
        )),
        "V2",
    ); // "ropo"
    assert_only(
        &run(&graph(
            swap_node("n2", |n| n.spans = vec![(0, 5)]),
            base_edges(),
        )),
        "V2",
    ); // "Tropo"
       // an Uncertainty node is not a typed mention: a fragment is not a V2 failure
    assert_eq!(
        codes(&run(&graph(
            swap_node("n10", |n| n.spans = vec![(1, 5)]),
            base_edges()
        ))),
        ["V4"]
    );
}

#[test]
fn word_boundary_table() {
    let cases: [(&[u8], &[u8], bool); 6] = [
        (b"", b"", true),
        (b" ", b".", true),
        (b"x", b"", false),
        (b"", b"9", false),
        (b"(", b")", true),
        ("é".as_bytes(), b"", false),
    ];
    for (left, right, whole) in cases {
        let doc = [left, b"pain", right].concat();
        assert_eq!(
            on_word_boundaries(&doc, left.len(), left.len() + 4),
            whole,
            "{left:?} {right:?}"
        );
    }
}

#[test]
fn v3_ids_and_endpoints() {
    let mut nodes = base_nodes();
    nodes.push(node("n2", "Fact", "chest_pain", &[sp(b"Chest pain")]));
    assert!(codes(&run(&graph(nodes, base_edges()))).contains(&"V3"));
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e11", |e| e.to = "n99".into()),
        )),
        "V3",
    );
    assert!(codes(&run(&graph(
        swap_node("n10", |n| n.id = "n010".into()),
        base_edges()
    )))
    .contains(&"V3"));
    assert!(codes(&run(&graph(
        swap_node("n10", |n| n.id = "x10".into()),
        base_edges()
    )))
    .contains(&"V3"));
    let mut dup = base_edges();
    dup.push(dup.last().unwrap().clone());
    assert!(codes(&run(&graph(base_nodes(), dup))).contains(&"V3"));
    let bad_edge = swap_edge("e13", |e| e.id = "e013".into());
    assert_only(&run(&graph(base_nodes(), bad_edge)), "V3");
}

#[test]
fn v4_one_contains_tree() {
    let orphan: Vec<Edge> = base_edges()
        .into_iter()
        .filter(|e| !(e.rel == "Contains" && e.to == "n10"))
        .collect();
    assert_only(&run(&graph(base_nodes(), orphan)), "V4");
    let mut two = base_edges();
    let mut extra = edge("e99", "Contains", "n1", "n6", &[]);
    extra.origin = "structural".into();
    two.push(extra);
    assert_only(&run(&graph(base_nodes(), two)), "V4"); // two parents
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e1", |e| e.from = "n5".into()),
        )),
        "V4",
    ); // outside its parent
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e1", |e| e.origin = "inferred".into()),
        )),
        "V4",
    );
    let mut nodes = base_nodes();
    nodes.push(structural(node("n11", "Document", "document", &[])));
    assert!(codes(&run(&graph(nodes, base_edges()))).contains(&"V4")); // two Documents
    assert_only(
        &run(&graph(
            swap_node("n0", |n| n.spans = vec![(0, 1)]),
            base_edges(),
        )),
        "V4",
    );
    assert_only(
        &run(&graph(swap_node("n6", |n| n.spans = vec![]), base_edges())),
        "V4",
    ); // span-less Fact
       // a cycle of sentences that never reaches the Document
    let mut edges: Vec<Edge> = base_edges()
        .into_iter()
        .filter(|e| e.id != "e4" && e.id != "e0")
        .collect();
    for (id, a, b) in [("e99", "n5", "n1"), ("e98", "n1", "n5")] {
        let mut e = edge(id, "Contains", a, b, &[]);
        e.origin = "structural".into();
        edges.push(e);
    }
    assert!(codes(&run(&graph(base_nodes(), edges))).contains(&"V4"));
    assert!(codes(&run(&graph(
        base_nodes(),
        swap_edge("e0", |e| e.to = "n2".into())
    )))
    .contains(&"V4"));
    // the Document has a parent; a span-less Entity under a Sentence; a Contains self-loop
    let mut edges = base_edges();
    let mut up = edge("e98", "Contains", "n1", "n0", &[]);
    up.origin = "structural".into();
    edges.push(up);
    assert!(codes(&run(&graph(base_nodes(), edges))).contains(&"V4"));
    assert_eq!(
        codes(&run(&graph(
            base_nodes(),
            swap_edge("e7", |e| e.from = "n1".into())
        ))),
        ["V4"]
    );
    assert!(codes(&run(&graph(
        base_nodes(),
        swap_edge("e9", |e| e.from = "n10".into())
    )))
    .contains(&"V4"));
}

#[test]
fn v5_vocabulary_and_schema() {
    assert_only(
        &run(&graph(
            swap_node("n6", |n| n.ty = "myocarditis".into()),
            base_edges(),
        )),
        "V5",
    );
    assert!(codes(&run(&graph(
        swap_node("n6", |n| n.kind = "Entity".into()),
        base_edges()
    )))
    .contains(&"V5"));
    assert!(codes(&run(&graph(
        swap_node("n6", |n| n.kind = "Phrase".into()),
        base_edges()
    )))
    .contains(&"V5"));
    assert_only(
        &run(&graph(
            swap_node("n6", |n| n.polarity = "Inherit".into()),
            base_edges(),
        )),
        "V5",
    );
    assert_only(
        &run(&graph(
            swap_node("n6", |n| n.modality = "present".into()),
            base_edges(),
        )),
        "V5",
    );
    assert_only(
        &run(&graph(
            swap_node("n6", |n| n.origin = "guessed".into()),
            base_edges(),
        )),
        "V5",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e11", |e| e.modality = "Inherit".into()),
        )),
        "V5",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e11", |e| e.rel = "during_stay".into()),
        )),
        "V5",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e11", |e| e.to = "n7".into()),
        )),
        "V5",
    ); // wrong endpoint types
    let mut two = base_edges();
    two.push(edge("e99", "result_of", "n2", "n3", &[sp(b"was")]));
    assert_only(&run(&graph(base_nodes(), two)), "V5"); // single-valued group
}

#[test]
fn v6_edge_origin_against_cue_spans() {
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e10", |e| e.cue_spans = vec![]),
        )),
        "V6",
    );
    assert_only(
        &run(&graph(
            base_nodes(),
            swap_edge("e13", |e| e.cue_spans = vec![sp(b"by")]),
        )),
        "V6",
    );
    let structural_no_cue = swap_edge("e10", |e| {
        e.origin = "structural".into();
        e.cue_spans = vec![];
    });
    assert!(run(&graph(base_nodes(), structural_no_cue)).ok());
}

#[test]
fn v7_values_are_re_read() {
    assert_only(
        &run(&graph(
            swap_node("n3", |n| n.value = q("0.4", "ng_per_ml")),
            base_edges(),
        )),
        "V7",
    );
    assert_only(
        &run(&graph(
            swap_node("n3", |n| n.value = q("0.040", "ng_per_ml")),
            base_edges(),
        )),
        "V7",
    );
    assert_only(
        &run(&graph(
            swap_node("n3", |n| n.value = q("0.04", "ng_per_l")),
            base_edges(),
        )),
        "V7",
    );
    let date = |n: &mut Node| {
        n.value = Some(Value::Date {
            y: 2021,
            m: 3,
            d: 5,
        })
    };
    assert_only(&run(&graph(swap_node("n4", date), base_edges())), "V7");
    assert_only(
        &run(&graph(swap_node("n7", |n| n.value = None), base_edges())),
        "V7",
    ); // value missing
    let on_fact = |n: &mut Node| {
        n.value = Some(Value::Duration {
            n: "2".into(),
            unit: "days".into(),
        })
    };
    assert_only(&run(&graph(swap_node("n6", on_fact), base_edges())), "V7");
    let two_spans = |n: &mut Node| n.spans.push(n.spans[0]);
    assert_only(&run(&graph(swap_node("n3", two_spans), base_edges())), "V7");
}

/// A reader that records the length of every span it is asked to read.
struct Counting<'a>(&'a std::cell::RefCell<Vec<usize>>, bool);

impl ValueReader for Counting<'_> {
    fn read_value(&self, kind: &str, b: &[u8]) -> Option<Value> {
        self.0.borrow_mut().push(b.len());
        if self.1 {
            DefaultReader.read_value(kind, b)
        } else {
            None
        }
    }
}

#[test]
fn v7_reader_is_injected_and_long_spans_are_refused_before_reading() {
    let calls = std::cell::RefCell::new(Vec::new());
    let raw = json::write(&base()).unwrap();
    let r = verify(
        &raw,
        DOC,
        &schema(),
        &Limits::default(),
        &Counting(&calls, false),
    );
    assert_eq!(codes(&r), ["V7"]);
    let doc = [DOC, b" ", &[b'x'; 100]].concat();
    let g = graph_for(
        &doc,
        swap_node("n3", |n| n.spans = vec![(0, doc.len() as i64)]),
        base_edges(),
    );
    calls.borrow_mut().clear();
    let r = verify(
        &json::write(&g).unwrap(),
        &doc,
        &schema(),
        &Limits::default(),
        &Counting(&calls, true),
    );
    assert!(codes(&r).contains(&"V7"));
    assert!(calls.borrow().iter().all(|len| *len <= 64));
}

#[test]
fn v8_limits_before_parsing() {
    let raw = json::write(&base()).unwrap();
    let lim = |f: &dyn Fn(&mut Limits)| {
        let mut l = Limits::default();
        f(&mut l);
        l
    };
    let check = |raw: &[u8], doc: &[u8], l: Limits| verify(raw, doc, &schema(), &l, &DefaultReader);
    assert_only(
        &check(&raw, DOC, lim(&|l| l.max_bytes = raw.len() - 1)),
        "V8",
    );
    let deep = [vec![b'['; 100_000], vec![b']'; 100_000]].concat();
    assert_only(&check(&deep, DOC, Limits::default()), "V8");
    assert_only(&check(&raw, DOC, lim(&|l| l.n_max = 3)), "V8");
    assert_only(&check(&raw, DOC, lim(&|l| l.e_max = 3)), "V8");
    assert_only(&check(&raw, DOC, lim(&|l| l.max_doc = 10)), "V8");
    assert_only(&check(&raw, DOC, lim(&|l| l.max_str = 5)), "V8");
    assert_only(&check(&raw, DOC, lim(&|l| l.max_spans = 0)), "V8");
    assert_only(&check(&raw, DOC, lim(&|l| l.max_depth = 4)), "V8");
    assert!(check(&raw, DOC, lim(&|l| l.max_depth = 5)).ok()); // a real PG needs depth 5
}

/// Edit the canonical text of the fixture.
fn edited(from: &str, to: &str) -> Vec<u8> {
    let text = String::from_utf8(json::write(&base()).unwrap()).unwrap();
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1).into_bytes()
}

fn verify_raw(raw: &[u8]) -> Report {
    verify(raw, DOC, &schema(), &Limits::default(), &DefaultReader)
}

#[test]
fn v8_malformed_fields() {
    let n2 = r#"{"id":"n2","kind":"Fact","modality":"Present","origin":"extracted","polarity":"Affirmed","score":"0.91","spans":[[0,8]],"type":"troponin_test"}"#;
    let q = r#""value":{"mag":"0.04","t":"quantity","unit":"ng_per_ml"}"#;
    let date = r#""value":{"d":3,"m":5,"t":"date","y":2021}"#;
    let cases: Vec<(&str, String)> = vec![
        (r#""pg":1}"#, r#""pg":2}"#.into()),
        (r#""pg":1}"#, r#""pg":true}"#.into()),
        (r#""pg":1}"#, r#""pg":1,"extra":1}"#.into()),
        (r#""doc_len":82"#, r#""doc_len":-1"#.into()),
        (r#""doc_len":82"#, r#""doc_len":true"#.into()),
        (r#""doc_len":82"#, r#""doc_len":1048577"#.into()),
        (r#""doc_sha256":""#, r#""doc_sha256":"ABC","x":""#.into()),
        (n2, n2.replace("troponin_test", &"x".repeat(200))),
        (
            n2,
            n2.replace("[[0,8]]", &format!("[{}]", vec!["[0,8]"; 17].join(","))),
        ),
        (n2, n2.replace("[[0,8]]", "[[0,8,9]]")),
        (n2, n2.replace("[[0,8]]", r#"[["0",8]]"#)),
        (n2, n2.replace("[[0,8]]", "[[true,8]]")),
        (n2, n2.replace("[[0,8]]", "[0,8]")),
        (n2, n2.replace("[[0,8]]", "{}")),
        (n2, n2.replace(r#""0.91""#, r#""0.5000000""#)),
        (n2, n2.replace(r#""0.91""#, r#""0.910""#)),
        (n2, n2.replace(r#""0.91""#, r#""1.0""#)),
        (n2, n2.replace(r#""0.91""#, "1")),
        (
            n2,
            n2.replace(r#""id":"n2","#, r#""colour":"red","id":"n2","#),
        ),
        (n2, n2.replace(r#""origin":"extracted","#, "")),
        (n2, n2.replace(r#""id":"n2""#, r#""id":2"#)),
        (q, q.replace(r#""0.04""#, r#""4e-2""#)),
        (q, q.replace(r#""0.04""#, r#""01""#)),
        (q, q.replace(r#""quantity""#, r#""ratio""#)),
        (q, q.replace(r#""quantity""#, "5")),
        (q, q.replace(r#""ng_per_ml""#, "5")),
        (
            q,
            q.replace(r#""ng_per_ml""#, &format!("{:?}", "u".repeat(81))),
        ),
        (q, q.replace(r#","unit":"ng_per_ml""#, "")),
        (q, r#""value":null"#.into()),
        (q, r#""value":[]"#.into()),
        (date, date.replace("2021", r#""2021""#)),
        (date, date.replace(r#""y":2021"#, r#""y":2021,"z":1"#)),
        (r#""to":"n1"}"#, r#""to":7}"#.into()),
        (
            r#""cue_spans":[],"from":"n0","id":"e0""#,
            r#""cue_spans":"x","from":"n0","id":"e0""#.into(),
        ),
        (
            r#""cue_spans":[],"from":"n0","id":"e0""#,
            r#""from":"n0","id":"e0""#.into(),
        ),
        (r#""nodes":["#, r#""nodes":[[],"#.into()),
        (r#""nodes":["#, r#""nodes":{"x":["#.into()),
    ];
    for (from, to) in &cases {
        let raw = edited(from, to);
        assert_only(&verify_raw(&raw), "V8");
    }
    let mut raw = edited(r#""edges":["#, r#""edges":["#);
    let text = String::from_utf8(raw.clone()).unwrap();
    let cut = text.find(r#","edges":"#).unwrap();
    let end = text.find(r#","nodes":"#).unwrap();
    raw = format!("{}{}", &text[..cut], &text[end..]).into_bytes(); // no "edges" at all
    assert_only(&verify_raw(&raw), "V8");
}

#[test]
fn v8_not_pg_json() {
    let utf16: Vec<u8> = "{}".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let cases: [&[u8]; 14] = [
        b"",
        b"not json",
        br#"{"pg":1,"pg":1}"#,
        br#"{"pg":1.0}"#,
        br#"{"pg":NaN}"#,
        br#"{"pg":Infinity}"#,
        b"\xff\xfe",
        b"[]",
        br#""pg""#,
        &utf16,
        b"\xef\xbb\xbf{}",
        br#"{"pg":1e400}"#,
        br#"{"pg":-}"#,
        b"{} {}",
    ];
    for raw in cases {
        assert_only(&verify_raw(raw), "V8");
    }
}

#[test]
fn v8_hostile_numbers_strings_and_keys() {
    for (from, to) in [
        ("[[0,8]]", "[[0,9223372036854775808]]"), // 2^63: outside i64
        ("[[0,8]]", "[[-9223372036854775809,8]]"), // -2^63 - 1
        ("[[0,8]]", "[[0,100000000000000000000000000000]]"),
        ("[[0,8]]", "[[0.0,8]]"),
        ("[[0,8]]", "[[0,8e0]]"),
        (r#""type":"troponin_test""#, r#""type":"\ud800""#), // a lone surrogate
        (r#""type":"troponin_test""#, r#""type":"\udfff""#),
        (
            r#""type":"troponin_test""#,
            r#""type":"x","type":"troponin_test""#,
        ),
        (r#""mag":"0.04""#, r#""mag":"0.04","mag":"0.04""#),
        (r#""type":"troponin_test""#, "\"type\":\"\u{1}\""),
    ] {
        assert_only(&verify_raw(&edited(from, to)), "V8");
    }
    // the 64-bit extremes still parse, and are V1 failures (as in Python since PG-3)
    let r = verify_raw(&edited(
        r#""cue_spans":[[9,12]]"#,
        r#""cue_spans":[[-9223372036854775808,9223372036854775807]]"#,
    ));
    assert_eq!(codes(&r), ["V1"]);
    // a surrogate pair is one character, written back as the same escapes
    let r = verify_raw(&edited(
        r#""type":"troponin_test""#,
        r#""type":"\ud83d\ude00""#,
    ));
    assert_eq!(codes(&r), ["V5"]);
    // invalid UTF-8 bytes inside a string
    let mut raw = json::write(&base()).unwrap();
    let at = raw.windows(6).position(|w| w == b"\"type\"").unwrap() + 8;
    raw.insert(at, 0xff);
    assert_only(&verify_raw(&raw), "V8");
}

#[test]
fn nesting_depth_ignores_brackets_in_strings() {
    assert_eq!(nesting_depth(br#"{"a":1}"#, 9), 1);
    assert_eq!(nesting_depth(br#"{"a":[[1]]}"#, 9), 3);
    assert_eq!(nesting_depth(br#"{"a":"[[[["}"#, 9), 1);
    assert_eq!(nesting_depth(br#"{"a":"\"[[[["}"#, 9), 1); // an escaped quote stays in the string
    assert_eq!(nesting_depth(&[b'['; 50], 5), 6); // stops at cap + 1
    assert_eq!(nesting_depth(b"]]][[", 5), 0); // unbalanced closers do not count as depth
    assert_eq!(nesting_depth(&json::write(&base()).unwrap(), 9), 5); // what a real PG needs
}

#[test]
fn v9_is_reported_not_gated() {
    let nodes: Vec<Node> = base_nodes().into_iter().filter(|n| n.id != "n9").collect();
    let edges: Vec<Edge> = base_edges().into_iter().filter(|e| e.to != "n9").collect();
    let r = run(&graph(nodes, edges));
    assert!(r.ok());
    let before = run(&base()).unaccounted_bytes.unwrap();
    assert_eq!(r.unaccounted_bytes.unwrap(), before + (s3().1 - s3().0));
}

/// A graph that fails V1 on 200 nodes keeps 64 V1 messages and one summary
/// (the PG-3 security review); the code set and the V9 measure are exact.
#[test]
fn failure_messages_are_capped_per_check() {
    let mut nodes = base_nodes();
    let mut edges = base_edges();
    let far = DOC.len() as i64 + 10;
    for k in 0..200 {
        nodes.push(structural(node(
            &format!("n{}", 1000 + k),
            "Discarded",
            "boilerplate",
            &[(far, far + 1)],
        )));
        edges.push(structural_edge(
            &format!("e{}", 1000 + k),
            "n0",
            &format!("n{}", 1000 + k),
        ));
    }
    let r = run(&graph(nodes, edges));
    assert_eq!(codes(&r), ["V1"]);
    let v1: Vec<&str> = r.failures.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(v1.len(), MAX_MESSAGES_PER_CHECK + 1);
    assert_eq!(
        *v1.last().unwrap(),
        "... and 136 more V1 failures (64 messages are kept per check)"
    );
    assert_eq!(r.unaccounted_bytes, run(&base()).unaccounted_bytes); // spans outside D cover nothing
                                                                     // At the cap exactly, no summary.
    let mut nodes = base_nodes();
    let mut edges = base_edges();
    for k in 0..64 {
        nodes.push(structural(node(
            &format!("n{}", 1000 + k),
            "Discarded",
            "boilerplate",
            &[(far, far + 1)],
        )));
        edges.push(structural_edge(
            &format!("e{}", 1000 + k),
            "n0",
            &format!("n{}", 1000 + k),
        ));
    }
    assert_eq!(run(&graph(nodes, edges)).failures.len(), 64);
}

fn structural_edge(id: &str, from: &str, to: &str) -> Edge {
    let mut e = edge(id, "Contains", from, to, &[]);
    e.origin = "structural".into();
    e
}

#[test]
fn v10_input_must_be_canonical() {
    let canonical = json::write(&base()).unwrap();
    let text = String::from_utf8(canonical.clone()).unwrap();
    let not_canonical = [
        text.replacen(":", ": ", 1),
        format!("{text}\n"),
        format!(" {text}"),
        text.replacen(r#"{"doc_len":82,"doc_sha256":"#, r#"{"doc_sha256":"#, 1)
            .replacen(r#","edges":"#, r#","doc_len":82,"edges":"#, 1),
        text.replacen(r#""kind":"Fact""#, r#""kind":"F\u0061ct""#, 1),
        text.replacen(r#""score":"0.91","#, r#""score":null,"#, 1),
        text.replacen("[[0,8]]", "[[-0,8]]", 1),
    ];
    for raw in not_canonical {
        assert_only(&verify_raw(raw.as_bytes()), "V10");
    }
    // node order and edge order are part of the canonical form
    let g = json::read(&canonical, &Limits::default()).unwrap();
    let mut swapped = g.clone();
    swapped.nodes.swap(1, 2);
    let mut reordered = g.clone();
    reordered.edges.reverse();
    for g in [swapped, reordered] {
        let raw = unsorted_write(&g);
        assert_only(&verify_raw(&raw), "V10");
    }
    // an id without a number has no canonical form at all
    let r = verify_raw(&edited(r#""id":"n10""#, r#""id":"n-1""#));
    assert!(codes(&r).contains(&"V10"));
}

/// The writer's output for `g` with nodes and edges in the order given: built
/// by writing a graph whose ids sort into that order, then restoring the ids.
fn unsorted_write(g: &Graph) -> Vec<u8> {
    let mut text = String::from("{\"doc_len\":82,\"doc_sha256\":\"");
    text.push_str(&g.doc_sha256);
    text.push_str("\",\"edges\":[");
    let edges: Vec<String> = g
        .edges
        .iter()
        .map(|e| {
            let one = Graph {
                nodes: vec![],
                edges: vec![e.clone()],
                ..g.clone()
            };
            let t = String::from_utf8(json::write(&one).unwrap()).unwrap();
            t[t.find("\"edges\":[").unwrap() + 9..t.find("],\"nodes\"").unwrap()].to_string()
        })
        .collect();
    text.push_str(&edges.join(","));
    text.push_str("],\"nodes\":[");
    let nodes: Vec<String> = g
        .nodes
        .iter()
        .map(|n| {
            let one = Graph {
                nodes: vec![n.clone()],
                edges: vec![],
                ..g.clone()
            };
            let t = String::from_utf8(json::write(&one).unwrap()).unwrap();
            t[t.find("\"nodes\":[").unwrap() + 9..t.find("],\"pg\"").unwrap()].to_string()
        })
        .collect();
    text.push_str(&nodes.join(","));
    text.push_str("],\"pg\":1}");
    text.into_bytes()
}

#[test]
fn every_failure_is_reported_at_once() {
    let mut nodes = swap_node("n6", |n| n.ty = "myocarditis".into());
    nodes[3].value = q("9", "ng_per_ml");
    let edges = swap_edge("e10", |e| e.cue_spans = vec![]);
    let mut g = graph(nodes, edges);
    g.doc_len += 1;
    let r = run(&g);
    assert_eq!(codes(&r), ["V0", "V5", "V6", "V7"]);
    assert_eq!(r.failures.len(), 6); // V5 three times: the type, and the two edges from it
    assert!(r.failures.iter().all(|f| !f.message.is_empty()));
    assert!(r.failures[0].to_string().starts_with("V0: "));
}

#[test]
fn check_graph_alone_and_verify_and_rewrite() {
    let (failures, unaccounted) = check_graph(&base(), DOC, &schema(), &DefaultReader);
    assert!(failures.is_empty());
    assert_eq!(Some(unaccounted), run(&base()).unaccounted_bytes);
    let raw = json::write(&base()).unwrap();
    let spaced = String::from_utf8(raw.clone())
        .unwrap()
        .replacen(':', ": ", 1);
    let (r, rewrite) = verify_and_rewrite(
        spaced.as_bytes(),
        DOC,
        &schema(),
        &Limits::default(),
        &DefaultReader,
    );
    assert_eq!(codes(&r), ["V10"]);
    assert_eq!(rewrite.unwrap(), raw); // the writer's view of the same graph
    let (r, rewrite) = verify_and_rewrite(b"[", DOC, &schema(), &Limits::default(), &DefaultReader);
    assert_eq!((codes(&r), rewrite), (vec!["V8"], None));
    let big_doc = vec![b'x'; (1 << 20) + 1];
    let (r, rewrite) = verify_and_rewrite(
        &raw,
        &big_doc,
        &schema(),
        &Limits::default(),
        &DefaultReader,
    );
    assert_eq!(codes(&r), ["V8"]);
    assert_eq!(r.unaccounted_bytes, None);
    assert_eq!(rewrite.unwrap(), raw); // the graph still parsed
}

// ---------------------------------------------------------------------------
// Lowering and comparison
// ---------------------------------------------------------------------------

#[test]
fn lowering_writes_whitelisted_tokens_only() {
    let r = run(&base());
    let lines = lower(r.verified.as_ref().unwrap(), "c7").unwrap();
    for want in [
        "relate node(c7, n2, troponin_test, affirmed, present, extracted)",
        "relate value(c7, n3, quantity(0.04, ng_per_ml))",
        "relate value(c7, n4, date(2021, 5, 3))",
        "relate value(c7, n7, duration(2, days))",
        "relate node(c7, n10, untyped, uncertain, present, extracted)",
        "relate edge(c7, e12, after, n6, n7, extracted)",
        "relate edge(c7, e0, contains, n0, n1, structural)",
        "relate edge(c7, e13, about_subject, n6, n8, inferred)",
    ] {
        assert!(lines.iter().any(|l| l == want), "{want}");
    }
    assert_eq!(
        lines[0],
        "relate node(c7, n0, document, affirmed, present, structural)"
    );
    assert_eq!(lines.len(), 11 + 3 + 14);
    for l in &lines {
        assert!(
            l.chars()
                .all(|c| c.is_ascii_alphanumeric() || " ,()._".contains(c)),
            "{l}"
        );
    }
}

#[test]
fn lowering_refuses_bad_atoms() {
    let r = run(&base());
    let v = r.verified.as_ref().unwrap();
    for bad in ["C0", "c0) relate x(", "", "0c"] {
        let err = lower(v, bad).unwrap_err();
        assert!(err.to_string().contains("document atom"), "{err}");
        assert!(lower_cmp(bad, &[]).is_err());
    }
    assert_eq!(atom("c0", "x"), Ok("c0"));
    assert!(lower_value(&Value::Quantity {
        mag: "1".into(),
        unit: "Bad".into()
    })
    .is_err());
    assert!(lower_value(&Value::Duration {
        n: "1".into(),
        unit: "x y".into()
    })
    .is_err());
}

/// Lowering re-checks every token itself (the PG-3 security review): a token
/// that is not on its slot's whitelist is refused even if it got past the
/// verifier. (A whole `Verified` graph with such tokens can only be made by
/// the V5-skipping control build; `tests/control.rs` lowers one.)
#[test]
fn lowering_checks_every_token_without_trusting_v5() {
    let injected = "x), evil(y";
    let e = lower_rel(injected).unwrap_err();
    assert_eq!(
        (e.what, e.expected),
        ("relation", "a lowercase Adj-Lang atom")
    );
    assert!(lower_rel("Contains").is_ok()); // an IR relation: snake_case
    for (mag, unit) in [
        (injected, "ng_per_ml"),
        ("1e5", "ng_per_ml"),
        ("1", injected),
    ] {
        let q = Value::Quantity {
            mag: mag.into(),
            unit: unit.into(),
        };
        let d = Value::Duration {
            n: mag.into(),
            unit: unit.into(),
        };
        assert!(
            lower_value(&q).is_err() && lower_value(&d).is_err(),
            "{mag} {unit}"
        );
    }
    let bad = |result: &str, limit: &str| Cmp {
        result: result.into(),
        limit: limit.into(),
        relation: Relation::Gt,
    };
    assert!(lower_cmp("c0", &[bad("n1", "n2")]).is_ok());
    for (r, l) in [(injected, "n2"), ("n1", "e2"), ("n01", "n2"), ("n1", "")] {
        let e = lower_cmp("c0", &[bad(r, l)]).unwrap_err();
        assert_eq!(e.expected, "a node id n<k>", "{r} {l}");
    }
}

#[test]
fn ir_names_lower_to_snake_case_and_cite_finds_spans() {
    assert_eq!(lower_rel("SameAs").unwrap(), "same_as");
    assert_eq!(lower_rel("result_of").unwrap(), "result_of");
    let polar = swap_node("n6", |n| {
        n.polarity = "Denied".into();
        n.modality = "FamilyHistory".into();
    });
    let r = run(&graph(polar, base_edges()));
    let lines = lower(r.verified.as_ref().unwrap(), "c0").unwrap();
    assert!(lines.contains(
        &"relate node(c0, n6, chest_pain, denied, family_history, extracted)".to_string()
    ));
    let v = run(&base()).verified.unwrap();
    let got = cite(&v, &["n3", "e10", "n99"]);
    assert_eq!(got[0], ("n3".to_string(), Some(vec![sp(b"0.04 ng/mL")])));
    assert_eq!(got[1], ("e10".to_string(), Some(vec![sp(b"was")])));
    assert_eq!(got[2], ("n99".to_string(), None));
}

/// A troponin result with a reference limit: "0.05 ng/mL ref 0.04 ng/mL".
fn troponin(
    limit_text: &str,
    limit_value: Option<Value>,
    result_text: &str,
    result_value: Option<Value>,
) -> Report {
    let doc = format!("Troponin {result_text} ref {limit_text}.");
    let doc = doc.as_bytes();
    let schema = Schema::from_json(
        br#"{"name":"adj110t","types":{"Document":["document"],"Sentence":["sentence"],"Fact":["troponin_test"],
        "Quantity":["result_value","reference_limit"]},
        "rels":{"result_of":[["result_value","troponin_test"]],"limit_of":[["reference_limit","result_value"]]},
        "functional":[["result_of"],["limit_of"]]}"#,
    )
    .unwrap();
    let mut n3 = node(
        "n3",
        "Quantity",
        "result_value",
        &[sp_in(doc, result_text.as_bytes())],
    );
    n3.value = result_value;
    let mut n4 = node(
        "n4",
        "Quantity",
        "reference_limit",
        &[sp_in(doc, limit_text.as_bytes())],
    );
    n4.value = limit_value;
    let nodes = vec![
        structural(node("n0", "Document", "document", &[])),
        structural(node("n1", "Sentence", "sentence", &[(0, doc.len() as i64)])),
        node("n2", "Fact", "troponin_test", &[sp_in(doc, b"Troponin")]),
        n3,
        n4,
    ];
    let mut edges: Vec<Edge> = [
        ("e0", "n0", "n1"),
        ("e1", "n1", "n2"),
        ("e2", "n1", "n3"),
        ("e3", "n1", "n4"),
    ]
    .iter()
    .map(|(id, a, b)| {
        let mut e = edge(id, "Contains", a, b, &[]);
        e.origin = "structural".into();
        e
    })
    .collect();
    edges.push(edge("e4", "result_of", "n3", "n2", &[sp_in(doc, b"ref")]));
    edges.push(edge("e5", "limit_of", "n4", "n3", &[sp_in(doc, b"ref")]));
    let g = graph_for(doc, nodes, edges);
    verify(
        &json::write(&g).unwrap(),
        doc,
        &schema,
        &Limits::default(),
        &DefaultReader,
    )
}

#[test]
fn compare_is_exact_and_refuses_other_units() {
    let cases = [
        (
            "0.04 ng/mL",
            "0.04",
            "0.05 ng/mL",
            "0.05",
            Some(Relation::Gt),
        ),
        (
            "0.04 ng/mL",
            "0.04",
            "0.040 ng/mL",
            "0.040",
            Some(Relation::Eq),
        ),
        (
            "0.04 ng/mL",
            "0.04",
            "0.0401 ng/mL",
            "0.0401",
            Some(Relation::Gt),
        ),
        ("10 ng/mL", "10", "9.9 ng/mL", "9.9", Some(Relation::Lt)),
        ("0.04 ng/mL", "0.04", "30 ng/L", "30", None),
    ];
    for (lt, lm, rt, rm, want) in cases {
        let unit = |t: &str| {
            if t.ends_with("ng/L") {
                "ng_per_l"
            } else {
                "ng_per_ml"
            }
        };
        let r = troponin(lt, q(lm, unit(lt)), rt, q(rm, unit(rt)));
        let v = r
            .verified
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", r.failures));
        let got = compare(v);
        match want {
            None => assert!(got.is_empty()),
            Some(rel) => {
                assert_eq!(got.len(), 1);
                assert_eq!(
                    (
                        got[0].result.as_str(),
                        got[0].limit.as_str(),
                        got[0].relation
                    ),
                    ("n3", "n4", rel)
                );
                assert_eq!(
                    lower_cmp("c0", &got).unwrap(),
                    [format!("relate cmp(c0, n3, n4, {})", rel.atom())]
                );
            }
        }
    }
}

#[test]
fn decimal_comparison_table() {
    use std::cmp::Ordering::*;
    for (a, b, want) in [
        ("0.04", "0.040", Equal),
        ("0.0401", "0.04", Greater),
        ("9.9", "10", Less),
        ("10", "9.99999", Greater),
        ("0", "0.000000000001", Less),
        (
            "123456789012.123456789012",
            "123456789012.123456789011",
            Greater,
        ),
        ("7", "7.0", Equal),
        ("1.5", "1.49", Greater),
    ] {
        assert_eq!(compare_decimal(a, b), Some(want), "{a} {b}");
        assert_eq!(compare_decimal(b, a), Some(want.reverse()), "{b} {a}");
    }
    assert_eq!(compare_decimal("1e5", "1"), None);
    assert_eq!(compare_decimal("1", "01"), None);
}

// ---------------------------------------------------------------------------
// Hostile inputs that must stay cheap
// ---------------------------------------------------------------------------

#[test]
fn a_long_hostile_chain_is_checked_in_linear_time() {
    // 20,000 Discarded nodes, each containing the next: V4 refuses every link
    // (a Discarded contains nothing) but the walk must stay one pass.
    let n = 20_000usize;
    let doc = vec![b'x'; n];
    let mut nodes = vec![structural(node("n0", "Document", "document", &[]))];
    let mut edges = Vec::new();
    for i in 1..n {
        nodes.push(node(
            &format!("n{i}"),
            "Discarded",
            "boilerplate",
            &[(i as i64 - 1, n as i64)],
        ));
        let mut e = edge(
            &format!("e{i}"),
            "Contains",
            &format!("n{}", i - 1),
            &format!("n{i}"),
            &[],
        );
        e.origin = "structural".into();
        edges.push(e);
    }
    let g = graph_for(&doc, nodes, edges);
    let raw = json::write(&g).unwrap();
    let lim = Limits {
        max_bytes: raw.len(),
        ..Limits::default()
    };
    let t = std::time::Instant::now();
    let r = verify(&raw, &doc, &schema(), &lim, &DefaultReader);
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
    assert_eq!(codes(&r), ["V4"]);
    assert_eq!(r.unaccounted_bytes, Some(0));
}

#[test]
fn a_contains_cycle_and_orphans_are_found() {
    // n1 -> n2 -> n1, never reaching the Document; and a node whose chain ends at an orphan root
    let nodes = vec![
        structural(node("n0", "Document", "document", &[])),
        structural(node("n1", "Sentence", "sentence", &[s1()])),
        structural(node("n2", "Sentence", "sentence", &[s1()])),
        node("n3", "Fact", "troponin_test", &[sp(b"Troponin")]),
    ];
    let mk = |id: &str, a: &str, b: &str| {
        let mut e = edge(id, "Contains", a, b, &[]);
        e.origin = "structural".into();
        e
    };
    let edges = vec![
        mk("e0", "n1", "n2"),
        mk("e1", "n2", "n1"),
        mk("e2", "n2", "n3"),
    ];
    let r = run(&graph(nodes, edges));
    assert_eq!(codes(&r), ["V4"]);
    let unreached = r
        .failures
        .iter()
        .filter(|f| f.message.contains("does not reach the Document"))
        .count();
    assert_eq!(unreached, 3);
}

#[test]
fn many_long_spans_cost_no_more_than_their_count() {
    // V9 sorts and merges spans; it never paints a byte map per span.
    let doc = vec![b'x'; 1 << 20];
    let mut nodes = vec![structural(node("n0", "Document", "document", &[]))];
    let mut edges = Vec::new();
    for i in 1..2000 {
        nodes.push(node(
            &format!("n{i}"),
            "Discarded",
            "boilerplate",
            &[(0, 1 << 20); 16],
        ));
        let mut e = edge(&format!("e{i}"), "Contains", "n0", &format!("n{i}"), &[]);
        e.origin = "structural".into();
        edges.push(e);
    }
    let g = graph_for(&doc, nodes, edges);
    let t = std::time::Instant::now();
    let r = run_doc(&g, &doc);
    assert!(t.elapsed().as_secs() < 20);
    assert!(r.ok(), "{:?}", r.failures.first());
    assert_eq!(r.unaccounted_bytes, Some(0));
}
