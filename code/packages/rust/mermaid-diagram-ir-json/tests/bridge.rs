//! Integration tests for the MD04 bridge: goldens, determinism, bounds,
//! errors, unsupported families and hostile data.
//!
//! Golden inputs and outputs are embedded with `include_str!`, so the tests
//! read no files at run time (capability gates scan test code too).  To
//! regenerate a golden after an intentional change, run the CLI with
//! `--pretty` on the `.mmd` file and review the diff.

use mermaid_diagram_ir_json::{convert, Bounds, Conversion, Status};
use serde_json::Value;

macro_rules! golden {
    ($($name:ident => $file:literal),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                let src = include_str!(concat!("golden/", $file, ".mmd"));
                let expected = include_str!(concat!("golden/", $file, ".json"));
                let out = convert(src, &Bounds::default());
                assert_eq!(out.status, Status::Ok);
                assert_eq!(out.pretty, expected, "golden {} drifted", $file);
                // The compact form is the same document.
                assert_eq!(parse(&out.json), parse(&out.pretty));
                assert!(out.json.ends_with("}\n") && !out.json[..out.json.len() - 1].contains('\n'));
            }
        )+
    };
}

golden! {
    golden_flow_shapes_lr => "flow_shapes_lr",
    golden_flow_diamond_td => "flow_diamond_td",
    golden_flow_bt => "flow_bt",
    golden_flow_rl => "flow_rl",
    golden_state_composite => "state_composite",
    golden_state_simple => "state_simple",
    golden_flow_hostile_labels => "flow_hostile_labels",
}

fn parse(json: &str) -> Value {
    serde_json::from_str(json).expect("bridge output must be valid JSON")
}

fn go(src: &str) -> (Conversion, Value) {
    let c = convert(src, &Bounds::default());
    let v = parse(&c.json);
    (c, v)
}

fn error_of(src: &str, bounds: &Bounds) -> Value {
    let c = convert(src, bounds);
    assert_eq!(c.status, Status::Error, "{}", c.pretty);
    let v = parse(&c.json);
    assert_eq!(v["status"], "error");
    // Never partial output: an error envelope has no diagram.
    assert!(v.get("diagram").is_none());
    v["error"].clone()
}

// ---- envelope --------------------------------------------------------------

#[test]
fn envelope_is_versioned_and_hashed() {
    let (c, v) = go("flowchart LR\nA-->B\n");
    assert_eq!(c.status, Status::Ok);
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["bridge"]["name"], "mermaid-diagram-ir-json");
    assert_eq!(v["parser"]["name"], "mermaid-parser");
    assert_eq!(v["parser"]["mermaid_compat"], "11.16.1");
    assert_eq!(v["source"]["bytes"], 19);
    assert_eq!(v["source"]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(v["family"], "flowchart");
    assert_eq!(v["diagram"]["kind"], "graph");
    assert_eq!(v["diagram"]["direction"], "lr");
}

#[test]
fn flowchart_accessibility_metadata_reaches_the_wire_ir() {
    let (_, v) = go(
        "flowchart LR\naccTitle: CLI remote command routing\naccDescr: The root selects a remote operation.\nA --> B\n",
    );
    assert_eq!(v["diagram"]["accessibility"]["title"], "CLI remote command routing");
    assert_eq!(v["diagram"]["accessibility"]["description"], "The root selects a remote operation.");
}

#[test]
fn hostile_accessibility_text_stays_data_in_the_wire_ir() {
    let (_, v) = go(
        "flowchart LR\naccTitle: <img src=x onerror=alert(1)>\naccDescr: javascript: and & remain plain text\nA --> B\n",
    );
    assert_eq!(v["diagram"]["accessibility"]["title"], "<img src=x onerror=alert(1)>");
    assert_eq!(v["diagram"]["accessibility"]["description"], "javascript: and & remain plain text");
    assert!(!v["diagram"]["accessibility"]["title"].as_str().unwrap().contains("\\u003c"));
}

#[test]
fn sha256_is_of_the_exact_bytes() {
    // sha256("abc") appears only if the hash covers the raw input; use a known
    // vector through an input that fails parsing but is still hashed.
    let c = convert("abc", &Bounds::default());
    let v = parse(&c.json);
    assert_eq!(
        v["source"]["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

// ---- determinism -----------------------------------------------------------

#[test]
fn same_input_same_bytes() {
    for src in [
        include_str!("golden/state_composite.mmd"),
        include_str!("golden/flow_shapes_lr.mmd"),
    ] {
        let a = convert(src, &Bounds::default());
        let b = convert(src, &Bounds::default());
        assert_eq!(a, b);
    }
}

#[test]
fn output_has_no_ambient_data() {
    let out = convert(
        include_str!("golden/state_composite.mmd"),
        &Bounds::default(),
    )
    .json;
    for forbidden in ["/home", "/tmp", "target", "localhost"] {
        assert!(!out.contains(forbidden), "{forbidden}");
    }
}

// ---- mapping ---------------------------------------------------------------

#[test]
fn flowchart_shapes_and_edge_kinds() {
    let (_, v) = go(include_str!("golden/flow_shapes_lr.mmd"));
    let shapes: Vec<_> = v["diagram"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["shape"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(shapes, ["rect", "diamond", "ellipse", "rounded_rect"]);
    let kinds: Vec<_> = v["diagram"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(kinds, ["directed", "directed", "undirected", "directed"]);
    assert_eq!(v["diagram"]["edges"][0]["label"]["text"], "go");
}

#[test]
fn all_four_directions() {
    for (dir, wire) in [
        ("TD", "tb"),
        ("TB", "tb"),
        ("BT", "bt"),
        ("LR", "lr"),
        ("RL", "rl"),
    ] {
        let (_, v) = go(&format!("flowchart {dir}\nA-->B\n"));
        assert_eq!(v["diagram"]["direction"], wire, "{dir}");
    }
    let (_, v) = go("graph\nA-->B\n");
    assert_eq!(v["diagram"]["direction"], "tb");
}

#[test]
fn state_groups_notes_and_extension_shapes() {
    let (_, v) = go(include_str!("golden/state_composite.mmd"));
    let d = &v["diagram"];
    assert_eq!(v["family"], "state");
    assert_eq!(d["groups"][0]["id"], "Busy");
    assert_eq!(d["groups"][0]["nodeIds"].as_array().unwrap().len(), 3);
    let note = d["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["sourceShape"] == "note")
        .unwrap();
    // Non-TS shapes degrade to "rect" and keep their real name.
    assert_eq!(note["shape"], "rect");
    let assoc = d["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["sourceKind"] == "note_association")
        .unwrap();
    assert_eq!(assoc["kind"], "undirected");
    assert_eq!(assoc["style"]["strokeWidth"], 1.5);
    // classDef lands in style (the state parser resolves it).
    let idle = d["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "Idle")
        .unwrap();
    assert_eq!(idle["style"]["fill"], "#f00");
    // An edge may target a composite-state group id.
    assert!(d["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["to"]["node"] == "Busy"));
}

#[test]
fn state_fork_is_a_bar_shaped_extension() {
    let (_, v) = go(include_str!("golden/state_simple.mmd"));
    let fk = v["diagram"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "fk")
        .unwrap();
    assert_eq!(fk["sourceShape"], "bar");
    assert_eq!(fk["shape"], "rect");
}

#[test]
fn optional_members_are_omitted_not_null() {
    let (c, v) = go("flowchart TD\nA-->B\n");
    assert!(!c.json.contains("null"));
    assert!(v["diagram"].get("title").is_none());
    assert!(v["diagram"].get("groups").is_none());
    assert!(v["diagram"]["nodes"][0].get("shape").is_none());
    assert!(v["diagram"]["nodes"][0].get("classes").is_none());
}

#[test]
fn empty_flowchart_is_a_valid_empty_graph() {
    let (c, v) = go("flowchart TD\n");
    assert_eq!(c.status, Status::Ok);
    assert_eq!(v["diagram"]["nodes"].as_array().unwrap().len(), 0);
    assert_eq!(v["diagram"]["edges"].as_array().unwrap().len(), 0);
}

// ---- unsupported -----------------------------------------------------------

#[test]
fn other_families_are_explicitly_unsupported() {
    for (src, family) in [
        ("sequenceDiagram\nA->>B: hi\n", "sequence"),
        ("classDiagram\nclass Animal\n", "class"),
        ("pie\n\"a\" : 1\n", "pie"),
        ("mindmap\n  root\n    child\n", "mindmap"),
        ("erDiagram\nA ||--o{ B : has\n", "er"),
    ] {
        let c = convert(src, &Bounds::default());
        assert_eq!(c.status, Status::Unsupported, "{family}");
        let v = parse(&c.json);
        assert_eq!(v["status"], "unsupported");
        assert_eq!(v["family"], family);
        assert_eq!(v["reason"], "family_not_supported");
        assert_eq!(
            v["supported_families"],
            serde_json::json!(["flowchart", "state"])
        );
        assert!(v.get("diagram").is_none());
    }
}

#[test]
fn unsupported_families_are_not_parsed_at_all() {
    // A malformed body in an unsupported family is still just "unsupported":
    // the bridge never spends parser time on it.
    let c = convert("sequenceDiagram\n@@@ not valid ###\n", &Bounds::default());
    assert_eq!(c.status, Status::Unsupported);
}

// ---- errors with spans -----------------------------------------------------

#[test]
fn unknown_header_is_an_error_with_span() {
    let e = error_of("nonsense\n", &Bounds::default());
    assert_eq!(e["code"], "unknown_diagram_type");
    assert_eq!(e["span"], serde_json::json!({"line": 1, "column": 1}));
    let e = error_of("", &Bounds::default());
    assert_eq!(e["code"], "unknown_diagram_type");
}

#[test]
fn malformed_flowchart_reports_the_parser_span() {
    let e = error_of("flowchart TD\nA --> B\nA --> \n", &Bounds::default());
    assert_eq!(e["code"], "parse_error");
    assert_eq!(e["message"], "missing node id");
    assert_eq!(e["span"], serde_json::json!({"line": 3, "column": 7}));
}

#[test]
fn parser_panics_are_contained_and_located() {
    for src in [
        "flowchart LR\n A -- text --> B\n",
        "flowchart TD\n  A --> B\n  classDef hot fill:#f00\n",
        "flowchart TD\n A -.-> B\n",
    ] {
        let e = error_of(src, &Bounds::default());
        assert_eq!(e["code"], "parser_rejected", "{src}");
        assert!(e["span"]["line"].as_u64().unwrap() >= 1, "{src}");
        assert!(e["message"].as_str().unwrap().len() < 300);
    }
}

#[test]
fn silently_misread_flowchart_statements_are_refused() {
    for kw in [
        "subgraph",
        "end",
        "style",
        "class",
        "click",
        "linkStyle",
        "direction",
    ] {
        let src = format!("flowchart TD\n  {kw} --> B\n");
        let result = convert(&src, &Bounds::default());
        // Either the parser itself rejects it, or the bridge does; never ok.
        assert_eq!(result.status, Status::Error, "{kw}");
    }
    let e = error_of(
        "flowchart TD\n  subgraph S1 [Group]\n    D --> E\n  end\n",
        &Bounds::default(),
    );
    assert_eq!(e["code"], "unsupported_syntax");
}

#[test]
fn xml_illegal_characters_are_rejected_with_their_position() {
    let e = error_of("flowchart TD\nA[a\u{1}b] --> B\n", &Bounds::default());
    assert_eq!(e["code"], "invalid_input");
    assert_eq!(e["span"], serde_json::json!({"line": 2, "column": 4}));
    let e = error_of("flowchart TD\nA[x\u{ffff}] --> B\n", &Bounds::default());
    assert_eq!(e["code"], "invalid_input");
    // TAB, LF and CR are fine.
    let c = convert("flowchart TD\r\n\tA --> B\r\n", &Bounds::default());
    assert_eq!(c.status, Status::Ok, "{}", c.pretty);
}

// ---- bounds ----------------------------------------------------------------

fn chain(nodes: usize) -> String {
    let mut s = String::from("flowchart TD\n");
    for i in 0..nodes - 1 {
        s.push_str(&format!("N{i} --> N{}\n", i + 1));
    }
    s
}

#[test]
fn input_bytes_bound_at_limit_minus_one_at_and_over() {
    let base = "flowchart TD\nA-->B\n";
    for (pad, ok) in [(-1i64, true), (0, true), (1, false)] {
        let target = 200usize;
        let b = Bounds {
            max_input_bytes: (target as i64 - pad) as usize,
            ..Bounds::default()
        };
        let src = format!("{base}%%{}\n", "x".repeat(target - base.len() - 3));
        assert_eq!(src.len(), target);
        let c = convert(&src, &b);
        if ok {
            assert_eq!(c.status, Status::Ok, "{pad}: {}", c.pretty);
        } else {
            assert_eq!(c.status, Status::Error);
            let v = parse(&c.json);
            assert_eq!(v["error"]["code"], "bound_exceeded");
            assert_eq!(v["error"]["bound"]["name"], "max_input_bytes");
            assert_eq!(v["error"]["bound"]["limit"], 199);
            assert_eq!(v["error"]["bound"]["actual"], 200);
            // Oversized input is not even hashed.
            assert!(v["source"].get("sha256").is_none());
        }
    }
}

#[test]
fn node_bound() {
    let b = Bounds {
        max_nodes: 10,
        ..Bounds::default()
    };
    assert_eq!(convert(&chain(9), &b).status, Status::Ok);
    assert_eq!(convert(&chain(10), &b).status, Status::Ok);
    let e = error_of(&chain(11), &b);
    assert_eq!(e["code"], "bound_exceeded");
    assert_eq!(
        e["bound"],
        serde_json::json!({"name": "max_nodes", "limit": 10, "actual": 11})
    );
}

#[test]
fn edge_bound() {
    let b = Bounds {
        max_edges: 5,
        ..Bounds::default()
    };
    assert_eq!(convert(&chain(5), &b).status, Status::Ok); // 4 edges
    assert_eq!(convert(&chain(6), &b).status, Status::Ok); // 5 edges
    let e = error_of(&chain(7), &b); // 6 edges
    assert_eq!(e["bound"]["name"], "max_edges");
    assert_eq!(e["bound"]["actual"], 6);
}

fn labelled(chars: usize) -> String {
    format!("flowchart TD\nA[{}] --> B\n", "é".repeat(chars))
}

#[test]
fn label_length_is_counted_in_characters() {
    let b = Bounds {
        max_label_chars: 20,
        ..Bounds::default()
    };
    assert_eq!(convert(&labelled(19), &b).status, Status::Ok);
    assert_eq!(convert(&labelled(20), &b).status, Status::Ok);
    let e = error_of(&labelled(21), &b);
    assert_eq!(
        e["bound"],
        serde_json::json!({"name": "max_label_chars", "limit": 20, "actual": 21})
    );
}

#[test]
fn id_length_bound() {
    let b = Bounds {
        max_id_bytes: 8,
        ..Bounds::default()
    };
    assert_eq!(
        convert("flowchart TD\nabcdefg --> B\n", &b).status,
        Status::Ok
    );
    assert_eq!(
        convert("flowchart TD\nabcdefgh --> B\n", &b).status,
        Status::Ok
    );
    let e = error_of("flowchart TD\nabcdefghi --> B\n", &b);
    assert_eq!(e["bound"]["name"], "max_id_bytes");
}

fn nested_states(depth: usize) -> String {
    let mut s = String::from("stateDiagram-v2\n");
    for i in 0..depth {
        s.push_str(&format!("state S{i} {{\n"));
    }
    s.push_str("a --> b\n");
    for _ in 0..depth {
        s.push_str("}\n");
    }
    s
}

#[test]
fn nesting_depth_bound() {
    let b = Bounds {
        max_nesting_depth: 3,
        ..Bounds::default()
    };
    assert_eq!(convert(&nested_states(2), &b).status, Status::Ok);
    let at = convert(&nested_states(3), &b);
    assert_eq!(at.status, Status::Ok, "{}", at.pretty);
    let e = error_of(&nested_states(4), &b);
    assert_eq!(
        e["bound"],
        serde_json::json!({"name": "max_nesting_depth", "limit": 3, "actual": 4})
    );
}

#[test]
fn group_bound() {
    let src = "stateDiagram-v2\nstate A {\n a --> b\n}\nstate B {\n c --> d\n}\n";
    let b = Bounds {
        max_groups: 2,
        ..Bounds::default()
    };
    assert_eq!(convert(src, &b).status, Status::Ok);
    let b = Bounds {
        max_groups: 1,
        ..Bounds::default()
    };
    assert_eq!(error_of(src, &b)["bound"]["name"], "max_groups");
}

#[test]
fn parser_depth_cap_is_a_structured_error() {
    let e = error_of(
        &nested_states(3000),
        &Bounds {
            max_input_bytes: 1 << 20,
            ..Bounds::default()
        },
    );
    assert_eq!(e["code"], "parse_error");
    assert!(e["message"].as_str().unwrap().contains("deeper"));
}

#[test]
fn output_bound_replaces_the_diagram_with_an_error() {
    let src = include_str!("golden/state_composite.mmd");
    let full = convert(src, &Bounds::default()).json.len();
    let ok = convert(
        src,
        &Bounds {
            max_output_bytes: full,
            ..Bounds::default()
        },
    );
    assert_eq!(ok.status, Status::Ok);
    let over = convert(
        src,
        &Bounds {
            max_output_bytes: full - 1,
            ..Bounds::default()
        },
    );
    assert_eq!(over.status, Status::Error);
    let v = parse(&over.json);
    assert_eq!(v["error"]["bound"]["name"], "max_output_bytes");
    assert!(v.get("diagram").is_none());
    assert!(over.json.len() < full);
    assert!(over.json.ends_with('\n'));
}

// ---- hostile data ----------------------------------------------------------

#[test]
fn html_and_script_labels_are_plain_data() {
    let (c, v) = go(include_str!("golden/flow_hostile_labels.mmd"));
    let text = v["diagram"]["nodes"][0]["label"]["text"].as_str().unwrap();
    assert!(text.contains("<script>alert(1)</script>"));
    // Nothing in the transport can form markup or close an enclosing script.
    assert!(!c.json.contains('<') && !c.json.contains('>') && !c.json.contains('&'));
    assert_eq!(
        v["diagram"]["edges"][1]["label"]["text"],
        "\"</script>&amp;\""
    );
}

#[test]
fn unicode_controls_and_bidi_are_escaped_but_preserved() {
    let src = "flowchart TD\nA[a\u{202e}b\u{2028}c\u{85}d\u{200f}e] --> B\n";
    let (c, v) = go(src);
    assert_eq!(c.status, Status::Ok, "{}", c.pretty);
    assert_eq!(
        v["diagram"]["nodes"][0]["label"]["text"],
        "a\u{202e}b\u{2028}c\u{85}d\u{200f}e"
    );
    for ch in ['\u{202e}', '\u{2028}', '\u{85}', '\u{200f}'] {
        assert!(!c.json.contains(ch));
    }
    assert!(c.json.contains("\\u202e"));
}

#[test]
fn very_long_unicode_is_bounded_not_truncated() {
    // 500 emoji is exactly the default limit and survives intact.
    let label = "😀".repeat(500);
    let (c, v) = go(&format!("flowchart TD\nA[{label}] --> B\n"));
    assert_eq!(c.status, Status::Ok);
    assert_eq!(
        v["diagram"]["nodes"][0]["label"]["text"].as_str().unwrap(),
        label
    );
    let e = error_of(
        &format!("flowchart TD\nA[{}] --> B\n", "😀".repeat(501)),
        &Bounds::default(),
    );
    assert_eq!(e["bound"]["actual"], 501);
}

#[test]
fn javascript_urls_and_style_injection_stay_inert_text() {
    let (_, v) = go("flowchart TD\nA[javascript:alert(1)] --> B[url(http://x/y)]\n");
    assert_eq!(
        v["diagram"]["nodes"][0]["label"]["text"],
        "javascript:alert(1)"
    );
    assert_eq!(v["diagram"]["nodes"][1]["label"]["text"], "url(http://x/y)");
    // And a hostile state style value is refused outright, not dropped.
    let e = error_of(
        "stateDiagram-v2\n[*] --> A\nclassDef evil fill:url(javascript:alert(1))\nclass A evil\n",
        &Bounds::default(),
    );
    assert!(matches!(
        e["code"].as_str().unwrap(),
        "invalid_value" | "parser_rejected" | "parse_error"
    ));
}
