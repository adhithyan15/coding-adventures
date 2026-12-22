//! Round-5 review: instance `parameters` were arbitrary JSON values, and
//! cloning them in `flatten` / `to_json` took 2-4x the charged memory (a 3.8 MB
//! object of 400k short keys x 8 copies peaked at 318 MB). The spec says
//! `parameters: dict[str, int | str]`, so that is now the whole language:
//! an integer in the i64 range or a string of at most 256 bytes, at most 64
//! per instance, at most `MAX_PARAMS_TOTAL` per document.

use coding_adventures_bounded_json::{json, JsonValue};
use gate_netlist_format::{
    Instance, Module, Netlist, NetlistError, MAX_NAME_LEN, MAX_PARAMS_PER_INSTANCE,
    MAX_PARAMS_TOTAL,
};

fn doc(params: &str) -> String {
    format!(
        r#"{{"format":"HNL","top":"t","modules":{{"t":{{"instances":[{{"name":"g","type":"CONST_0","parameters":{params}}}]}}}}}}"#
    )
}

#[test]
fn poc5_shapes_and_every_non_scalar_value_are_rejected() {
    for bad in [
        r#"{"k":{"a":1}}"#,
        r#"{"k":[1]}"#,
        r#"{"k":[]}"#,
        r#"{"k":{}}"#,
        r#"{"k":1.5}"#,
        r#"{"k":1e2}"#,
        r#"{"k":-0}"#,
        r#"{"k":0.0}"#,
        r#"{"k":1E400}"#,
        r#"{"k":true}"#,
        r#"{"k":false}"#,
        r#"{"k":null}"#,
        r#"{"k":9223372036854775808}"#,
        r#"{"k":18446744073709551615}"#,
        r#"{"k":-9223372036854775809}"#,
    ] {
        let e = Netlist::from_json(&doc(bad)).unwrap_err();
        assert!(matches!(e, NetlistError::Json(_)), "{bad}: {e}");
    }
    // the poc5 shape: one object of 400k short keys
    let keys: Vec<String> = (0..400_000).map(|i| format!("\"{i}\":1")).collect();
    let big = format!("{{\"k\":{{{}}}}}", keys.join(","));
    assert!(Netlist::from_json(&doc(&big)).is_err());
}

#[test]
fn scalar_edges_are_accepted() {
    let s256 = "x".repeat(MAX_NAME_LEN);
    let text = doc(&format!(
        r#"{{"a":0,"b":-9223372036854775808,"c":9223372036854775807,"d":"","e":"{s256}"}}"#
    ));
    let nl = Netlist::from_json(&text).unwrap();
    assert_eq!(nl.modules["t"].instances[0].parameters.len(), 5);
    assert_eq!(nl.flatten().unwrap(), nl);
    // one byte too long
    let long = "x".repeat(MAX_NAME_LEN + 1);
    assert!(Netlist::from_json(&doc(&format!(r#"{{"e":"{long}"}}"#))).is_err());
    // key too long
    assert!(Netlist::from_json(&doc(&format!(r#"{{"{long}":1}}"#))).is_err());
}

#[test]
fn the_per_instance_cap_is_exact() {
    let make = |n: usize| {
        let body: Vec<String> = (0..n).map(|i| format!("\"p{i}\":{i}")).collect();
        doc(&format!("{{{}}}", body.join(",")))
    };
    assert!(Netlist::from_json(&make(MAX_PARAMS_PER_INSTANCE)).is_ok());
    let e = Netlist::from_json(&make(MAX_PARAMS_PER_INSTANCE + 1)).unwrap_err();
    assert!(e.to_string().contains("parameters"), "{e}");
}

fn programmatic(params: Vec<(String, JsonValue)>, copies: usize) -> Netlist {
    let mut m = Module::new("t");
    for c in 0..copies {
        let mut i = Instance::new(format!("g{c}"), "CONST_0");
        for (k, v) in &params {
            i.parameters.insert(k.clone(), v.clone());
        }
        m.instances.push(i);
    }
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    nl
}

#[test]
fn programmatic_netlists_get_the_same_checks() {
    for v in [
        json!({"a": 1}),
        json!([1]),
        json!(1.5),
        json!(true),
        json!(null),
    ] {
        let nl = programmatic(vec![("k".into(), v)], 1);
        assert!(matches!(
            nl.flatten().unwrap_err(),
            NetlistError::LimitExceeded(_)
        ));
        assert!(nl.validate().errors.iter().any(|e| e.starts_with("LIMIT")));
    }
    let too_many: Vec<_> = (0..=MAX_PARAMS_PER_INSTANCE)
        .map(|i| (format!("p{i}"), json!(i)))
        .collect();
    let nl = programmatic(too_many, 1);
    assert!(nl.flatten().is_err());
    assert!(nl
        .validate()
        .errors
        .iter()
        .any(|e| e.contains("parameters (limit")));
    // an oversized string or key
    let nl = programmatic(vec![("k".into(), json!("x".repeat(257)))], 1);
    assert!(nl.flatten().is_err());
    let nl = programmatic(vec![("k".repeat(257), json!(1))], 1);
    assert!(nl.flatten().is_err());
}

#[test]
fn the_document_total_cap_is_enforced() {
    let per = MAX_PARAMS_PER_INSTANCE;
    let params: Vec<_> = (0..per).map(|i| (format!("p{i}"), json!(1))).collect();
    let inside = programmatic(params.clone(), (MAX_PARAMS_TOTAL as usize) / per);
    assert!(inside.validate().ok());
    let over = programmatic(params, (MAX_PARAMS_TOTAL as usize) / per + 1);
    assert!(over
        .validate()
        .errors
        .iter()
        .any(|e| e.contains("parameters in the whole netlist")));
}

#[test]
fn cloning_parameters_stays_inside_the_byte_budget() {
    // Worst accepted shape: 64 parameters with 256-byte keys and values on a
    // leaf cell, instantiated many times. Each copy is charged
    // 64 x (64 + 256 + 256) = 36 KiB, so flatten stops long before memory
    // does; hostile_memory.rs pins the peak heap of this shape.
    let params: Vec<_> = (0..MAX_PARAMS_PER_INSTANCE)
        .map(|i| (format!("{i:0>256}"), json!("v".repeat(256))))
        .collect();
    let mut leaf = Module::new("leaf");
    leaf.instances.push({
        let mut i = Instance::new("g", "CONST_0");
        for (k, v) in &params {
            i.parameters.insert(k.clone(), v.clone());
        }
        i
    });
    let mut top = Module::new("t");
    for c in 0..3_000 {
        top.instances.push(Instance::new(format!("u{c}"), "leaf"));
    }
    let mut nl = Netlist::new("t");
    nl.modules.insert("leaf".into(), leaf);
    nl.modules.insert("t".into(), top);
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn numbers_that_are_not_plain_i64_fail_closed() {
    // `-0` is a float spelling (the reader refuses it before parsing, so it is
    // never read as the integer 0), and so are the others; a number too big
    // for any integer type fails in the parser. Each is a typed `Json` error.
    for lit in ["-0", "-0.0", "0e0", "1.0"] {
        let e = Netlist::from_json(&doc(&format!(r#"{{"k":{lit}}}"#))).unwrap_err();
        assert!(matches!(e, NetlistError::Json(_)), "{lit}: {e}");
        assert!(e.to_string().contains("integer"), "{lit}: {e}");
    }
    let e = Netlist::from_json(&doc(r#"{"k":123456789012345678901234567890}"#)).unwrap_err();
    assert!(matches!(e, NetlistError::Json(_)), "{e}");
    assert!(Netlist::from_json(&doc(r#"{"k":0}"#)).is_ok());
}
