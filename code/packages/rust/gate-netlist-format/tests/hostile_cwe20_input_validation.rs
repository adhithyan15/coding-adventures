//! CWE-20 (Improper Input Validation): every field of the document, wrong in
//! every way we can think of. Each case must come back as a clean `Err` (from
//! `from_json`) or as validation/flatten *errors* - never a panic.

use coding_adventures_bounded_json::{json, serialize, JsonValue as Value};
use gate_netlist_format::{Netlist, NetlistError};

/// Text of a document value (compact, as the old `Value::to_string`).
fn text_of(v: &Value) -> String {
    serialize(v).unwrap()
}

/// Walk `path` (object keys / array indices) from `v`, creating a `null`
/// member for an object key that is not there yet, as `serde_json`'s
/// `IndexMut` did.
fn walk<'a>(v: &'a mut Value, path: &[&str]) -> &'a mut Value {
    let mut cur = v;
    for p in path {
        cur = match cur {
            Value::Array(items) => &mut items[p.parse::<usize>().unwrap()],
            Value::Object(members) => {
                let at = match members.iter().position(|(k, _)| k == p) {
                    Some(i) => i,
                    None => {
                        members.push((p.to_string(), Value::Null));
                        members.len() - 1
                    }
                };
                &mut members[at].1
            }
            _ => panic!("path {path:?} leaves the document"),
        };
    }
    cur
}

fn base() -> Value {
    json!({
      "format": "HNL", "version": "0.1.0", "level": "generic", "top": "t",
      "modules": {
        "t": {
          "ports": [{"name": "a", "dir": "input", "width": 1},
                    {"name": "y", "dir": "output", "width": 1}],
          "nets": [{"name": "n", "width": 1}],
          "instances": [
            {"name": "g", "type": "NOT",
             "connections": {"A": {"net": "a", "bits": [0]}, "Y": {"net": "n", "bits": [0]}},
             "parameters": {"k": 1}},
            {"name": "h", "type": "BUF",
             "connections": {"A": {"net": "n", "bits": [0]}, "Y": {"net": "y", "bits": [0]}}}
          ]
        }
      }
    })
}

/// Replace the value at `path` (object keys / array indices) with `new`.
fn set(path: &[&str], new: Value) -> String {
    let mut v = base();
    let cur = walk(&mut v, path);
    *cur = new;
    text_of(&v)
}

#[test]
fn the_base_document_is_valid() {
    let nl = Netlist::from_json(&text_of(&base())).unwrap();
    assert!(nl.validate().ok());
    assert!(nl.flatten().is_ok());
}

#[test]
fn cwe20_wrong_types_for_every_field_are_rejected() {
    let bad: Vec<(&[&str], Value)> = vec![
        (&["format"], json!(1)),
        (&["format"], json!(null)),
        (&["format"], json!("hnl")),
        (&["version"], json!(1)),
        (&["version"], json!("2.0.0")),
        (&["version"], json!("")),
        (&["level"], json!("quantum")),
        (&["level"], json!(0)),
        (&["top"], json!(7)),
        (&["top"], json!(null)),
        (&["modules"], json!([])),
        (&["modules"], json!("x")),
        (&["modules", "t"], json!(5)),
        (&["modules", "t", "ports"], json!({})),
        (&["modules", "t", "ports"], json!("p")),
        (&["modules", "t", "ports", "0"], json!(1)),
        (&["modules", "t", "ports", "0", "name"], json!(1)),
        (&["modules", "t", "ports", "0", "name"], json!(null)),
        (&["modules", "t", "ports", "0", "dir"], json!("sideways")),
        (&["modules", "t", "ports", "0", "dir"], json!("INPUT")),
        (&["modules", "t", "ports", "0", "dir"], json!(2)),
        (&["modules", "t", "ports", "0", "width"], json!("4")),
        (&["modules", "t", "ports", "0", "width"], json!(-1)),
        (&["modules", "t", "ports", "0", "width"], json!(1.5)),
        (&["modules", "t", "ports", "0", "width"], json!(null)),
        (
            &["modules", "t", "ports", "0", "width"],
            json!(18446744073709551615u64),
        ),
        (&["modules", "t", "nets"], json!(3)),
        (&["modules", "t", "nets", "0", "width"], json!([1])),
        (&["modules", "t", "nets", "0", "name"], json!({})),
        (&["modules", "t", "instances"], json!({})),
        (&["modules", "t", "instances", "0", "name"], json!(false)),
        (&["modules", "t", "instances", "0", "type"], json!(12)),
        (
            &["modules", "t", "instances", "0", "connections"],
            json!([]),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A"],
            json!("a"),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "net"],
            json!(0),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!("0"),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([-1]),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([0.5]),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([null]),
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([4294967296u64]),
        ),
        (
            &["modules", "t", "instances", "0", "parameters"],
            json!([1, 2]),
        ),
        (
            &["modules", "t", "instances", "0", "parameters"],
            json!("p"),
        ),
    ];
    for (path, v) in bad {
        let text = set(path, v.clone());
        let r = Netlist::from_json(&text);
        assert!(r.is_err(), "{path:?} = {v:?} was accepted");
    }
}

#[test]
fn cwe20_missing_required_fields_are_rejected() {
    for (path, key) in [
        (vec![], "top"),
        (vec![], "modules"),
        (vec!["modules", "t", "ports", "0"], "name"),
        (vec!["modules", "t", "ports", "0"], "dir"),
        (vec!["modules", "t", "ports", "0"], "width"),
        (vec!["modules", "t", "nets", "0"], "name"),
        (vec!["modules", "t", "nets", "0"], "width"),
        (vec!["modules", "t", "instances", "0"], "name"),
        (vec!["modules", "t", "instances", "0"], "type"),
        (
            vec!["modules", "t", "instances", "0", "connections", "A"],
            "net",
        ),
        (
            vec!["modules", "t", "instances", "0", "connections", "A"],
            "bits",
        ),
    ] {
        let mut v = base();
        let cur = walk(&mut v, &path);
        let Value::Object(members) = cur else {
            panic!("not an object");
        };
        members.retain(|(k, _)| k != key);
        assert!(
            Netlist::from_json(&text_of(&v)).is_err(),
            "missing {key} at {path:?}"
        );
    }
}

#[test]
fn cwe20_semantic_garbage_parses_but_is_flagged_never_panics() {
    // Structurally valid JSON that is nonsense as a netlist: each must be
    // reported by validate() and refused (or at least not crash) by flatten().
    let cases: Vec<(&[&str], Value, &str)> = vec![
        (&["top"], json!("nope"), "R1"),
        (
            &["modules", "t", "instances", "0", "type"],
            json!("MYSTERY"),
            "R2",
        ),
        (
            &["modules", "t", "instances", "0", "connections"],
            json!({}),
            "R3",
        ),
        (
            &["modules", "t", "instances", "0", "connections", "Z"],
            json!({"net": "a", "bits": [0]}),
            "R4",
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([0, 0]),
            "R5",
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "net"],
            json!("ghost"),
            "R6",
        ),
        (
            &["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([4294967295u64]),
            "R7",
        ),
        (
            &["modules", "t", "instances", "1", "connections", "Y", "net"],
            json!("n"),
            "R8",
        ),
    ];
    for (path, v, rule) in cases {
        let nl = Netlist::from_json(&set(path, v.clone())).unwrap();
        let r = nl.validate();
        assert!(
            r.errors.iter().any(|e| e.contains(rule)),
            "{rule}: {:?}",
            r.errors
        );
        // flatten must not panic; it may succeed only where the defect is not
        // one of its concerns (R3/R8 are about the whole circuit).
        let _ = nl.flatten();
    }
}

#[test]
fn cwe20_flatten_refuses_what_it_cannot_resolve() {
    for (path, v) in [
        (vec!["top"], json!("nope")),
        (
            vec!["modules", "t", "instances", "0", "type"],
            json!("MYSTERY"),
        ),
        (
            vec!["modules", "t", "instances", "0", "connections", "Z"],
            json!({"net": "a", "bits": [0]}),
        ),
        (
            vec!["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([0, 0]),
        ),
        (
            vec!["modules", "t", "instances", "0", "connections", "A", "net"],
            json!("ghost"),
        ),
        (
            vec!["modules", "t", "instances", "0", "connections", "A", "bits"],
            json!([7]),
        ),
    ] {
        let p: Vec<&str> = path.to_vec();
        let nl = Netlist::from_json(&set(&p, v)).unwrap();
        let e = nl.flatten().unwrap_err();
        assert!(!e.to_string().is_empty());
        assert!(!matches!(e, NetlistError::Json(_)));
    }
}

#[test]
fn cwe20_empty_and_odd_documents() {
    for text in [
        "",
        " ",
        "null",
        "true",
        "0",
        "\"s\"",
        "[]",
        "{}",
        "{\"format\":\"HNL\"}",
    ] {
        assert!(Netlist::from_json(text).is_err(), "{text:?}");
    }
    // an HNL with no modules at all parses, and is flagged by R1
    let nl = Netlist::from_json(r#"{"format":"HNL","top":"t","modules":{}}"#).unwrap();
    assert!(!nl.validate().ok());
    assert!(nl.flatten().is_err());
}

#[test]
fn cwe20_zero_width_ports_are_rejected_from_json_through_validate_and_flatten() {
    // JSON route: serde skips Port::new's assert, so the loader itself checks.
    let text = set(&["modules", "t", "ports", "0", "width"], json!(0));
    let e = Netlist::from_json(&text).unwrap_err();
    assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
    assert!(e.to_string().contains("width 0"), "{e}");
    // Programmatic route (struct literal, no loader): validate and flatten refuse it too.
    let mut nl = Netlist::from_json(&text_of(&base())).unwrap();
    nl.modules.get_mut("t").unwrap().ports[0].width = 0;
    assert!(nl.validate().errors.iter().any(|e| e.contains("width 0")));
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn cwe20_canonical_form_to_json_is_independent_of_insertion_order() {
    use gate_netlist_format::{Instance, Module, NetSlice, Port};
    let build = |reverse: bool| {
        let mut names: Vec<usize> = (0..12).collect();
        if reverse {
            names.reverse();
        }
        let mut nl = Netlist::new("m0");
        for &i in &names {
            let mut m = Module::new(format!("m{i}"));
            m.ports
                .push(Port::new("a", gate_netlist_format::Direction::Input, 1));
            let mut inst = Instance::new("g", "AND2");
            for &k in &names {
                inst.connections
                    .insert(format!("P{k}"), NetSlice::single("a", 0));
                inst.parameters.insert(format!("k{k}"), json!(k));
            }
            m.instances.push(inst);
            nl.modules.insert(m.name.clone(), m);
        }
        nl
    };
    let (a, b) = (build(false), build(true));
    assert_eq!(a, b);
    assert_eq!(a.to_json().unwrap(), b.to_json().unwrap());
    assert_eq!(a.to_json_pretty().unwrap(), b.to_json_pretty().unwrap());
    // keys really are sorted in the text
    let text = a.to_json().unwrap();
    let pos = |k: &str| text.find(&format!("\"{k}\":")).unwrap();
    assert!(pos("m0") < pos("m1") && pos("m1") < pos("m10") && pos("m10") < pos("m11"));
}

#[test]
fn cwe20_canonical_form_round_trip_is_a_fixed_point() {
    // to_json(from_json(s)) is stable: a second pass changes nothing, and
    // two differently ordered spellings of one netlist normalise to one text.
    let s1 = r#"{"format":"HNL","top":"t","modules":{"u":{"ports":[],"nets":[],"instances":[]},"t":{"instances":[{"name":"g","type":"BUF","connections":{"Y":{"net":"y","bits":[0]},"A":{"net":"a","bits":[0]}},"parameters":{"b":1,"a":"y"}}],"ports":[{"name":"a","dir":"input","width":1},{"name":"y","dir":"output","width":1}],"nets":[]}}}"#;
    let s2 = r#"{"modules":{"t":{"nets":[],"ports":[{"name":"a","dir":"input","width":1},{"name":"y","dir":"output","width":1}],"instances":[{"parameters":{"a":"y","b":1},"connections":{"A":{"net":"a","bits":[0]},"Y":{"net":"y","bits":[0]}},"type":"BUF","name":"g"}]},"u":{"nets":[],"instances":[],"ports":[]}},"top":"t","format":"HNL"}"#;
    let c1 = Netlist::from_json(s1).unwrap().to_json().unwrap();
    let c2 = Netlist::from_json(s2).unwrap().to_json().unwrap();
    assert_eq!(c1, c2);
    let again = Netlist::from_json(&c1).unwrap().to_json().unwrap();
    assert_eq!(c1, again);
    // flatten output is canonical too
    let f1 = Netlist::from_json(&c1)
        .unwrap()
        .flatten()
        .unwrap()
        .to_json()
        .unwrap();
    assert_eq!(f1, Netlist::from_json(&f1).unwrap().to_json().unwrap());
}
