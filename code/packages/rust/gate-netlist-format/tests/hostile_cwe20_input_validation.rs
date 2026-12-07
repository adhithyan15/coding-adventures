//! CWE-20 (Improper Input Validation): every field of the document, wrong in
//! every way we can think of. Each case must come back as a clean `Err` (from
//! `from_json`) or as validation/flatten *errors* - never a panic.

use gate_netlist_format::{Netlist, NetlistError};
use serde_json::{json, Value};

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
    let mut cur = &mut v;
    for p in path {
        cur = match p.parse::<usize>() {
            Ok(i) if cur.is_array() => &mut cur[i],
            _ => &mut cur[*p],
        };
    }
    *cur = new;
    v.to_string()
}

#[test]
fn the_base_document_is_valid() {
    let nl = Netlist::from_json(&base().to_string()).unwrap();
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
        assert!(r.is_err(), "{path:?} = {v} was accepted");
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
        let mut cur = &mut v;
        for p in &path {
            cur = match p.parse::<usize>() {
                Ok(i) if cur.is_array() => &mut cur[i],
                _ => &mut cur[*p],
            };
        }
        cur.as_object_mut().unwrap().remove(key);
        assert!(
            Netlist::from_json(&v.to_string()).is_err(),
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
