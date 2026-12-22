//! The HNL JSON format after the move off `serde`/`serde_json`.
//!
//! The golden files in `tests/golden/` were produced by the *previous*
//! implementation (the `serde` derive, `serde_json` 1.x) from the netlists
//! built below, before that dependency was removed; the two `object_param`
//! files were then hand-edited to turn their float parameters (`2.5`, `1.0`)
//! into integers (`2`, `7`), because the writer now refuses floats and the
//! serde code that could re-emit them is gone. Receipts and proofs bind
//! to a hash of this text, so these tests pin it byte for byte: compact and
//! pretty, with strings that exercise every escape, sorted maps, empty
//! containers, extreme integers, and (for hand-built netlists) nested
//! parameter values.
//!
//! The second half is the hostile-input side: the reader now has no derive to
//! lean on, so each rule it enforces is pinned here with a typed error and no
//! panic.

use coding_adventures_bounded_json::json;
use gate_netlist_format::{
    Direction, Instance, JsonValue, Level, Module, Net, NetSlice, Netlist, NetlistError, Port,
    MAX_JSON_BYTES, MAX_JSON_CONTAINERS, MAX_JSON_DEPTH, MAX_MODULES, MAX_NAME_LEN,
    MAX_PARAMS_PER_INSTANCE,
};

const SCALAR_COMPACT: &str = include_str!("golden/scalar_params.compact.json");
const SCALAR_PRETTY: &str = include_str!("golden/scalar_params.pretty.json");
const OBJECT_COMPACT: &str = include_str!("golden/object_param.compact.json");
const OBJECT_PRETTY: &str = include_str!("golden/object_param.pretty.json");

/// The netlist the golden files were written from. `with_object` adds a
/// parameter that only a hand-built netlist can carry.
fn golden_netlist(with_object: bool) -> Netlist {
    let mut nl = Netlist::new("top");
    nl.level = Level::Stdcell;
    let mut m = Module::new("top");
    m.ports.push(Port::new("a", Direction::Input, 2));
    m.ports.push(Port::new("y", Direction::Output, 1));
    m.ports.push(Port::new("io", Direction::Inout, 1));
    m.nets.push(Net::new("n\"q\\", 1));
    let mut g = Instance::new("g\u{1}\u{1f}\u{7f}é/\n\t\r\u{8}\u{c}😀", "AND2");
    g.connections.insert("B".into(), NetSlice::single("a", 1));
    g.connections.insert("A".into(), NetSlice::range("a", 1, 0));
    g.parameters.insert("z".into(), json!(i64::MIN));
    g.parameters.insert("k".into(), json!(i64::MAX));
    g.parameters.insert("s".into(), json!("a\"b\\c\u{2028}"));
    if with_object {
        g.parameters.insert(
            "o".into(),
            json!({"y": [1, 2, 7, null, true, {"b": 1, "a": []}], "x": {}}),
        );
    }
    m.instances.push(g);
    m.instances.push(Instance::new("empty", "CONST_0"));
    nl.modules.insert("top".into(), m);
    nl.modules.insert("aaa".into(), Module::new("aaa"));
    nl
}

#[test]
fn compact_output_is_byte_identical_to_the_serde_era() {
    assert_eq!(golden_netlist(false).to_json().unwrap(), SCALAR_COMPACT);
    assert_eq!(golden_netlist(true).to_json().unwrap(), OBJECT_COMPACT);
}

#[test]
fn pretty_output_is_byte_identical_to_the_serde_era() {
    assert_eq!(
        golden_netlist(false).to_json_pretty().unwrap(),
        SCALAR_PRETTY
    );
    assert_eq!(
        golden_netlist(true).to_json_pretty().unwrap(),
        OBJECT_PRETTY
    );
}

#[test]
fn the_golden_documents_read_back_and_rewrite_to_themselves() {
    for (compact, pretty) in [(SCALAR_COMPACT, SCALAR_PRETTY)] {
        for text in [compact, pretty] {
            let nl = Netlist::from_json(text).unwrap();
            assert_eq!(nl, golden_netlist(false));
            assert_eq!(nl.to_json().unwrap(), compact);
            assert_eq!(nl.to_json_pretty().unwrap(), pretty);
        }
    }
    // The object-valued parameter is outside the language of a document: a
    // reader refuses it, which is why the second pair is write-only.
    let e = Netlist::from_json(OBJECT_COMPACT).unwrap_err();
    assert!(matches!(e, NetlistError::Json(_)), "{e}");
}

// ---------------------------------------------------------------------------
// The reader's rules
// ---------------------------------------------------------------------------

fn doc(modules: &str) -> String {
    format!(r#"{{"format":"HNL","top":"t","modules":{modules}}}"#)
}

fn json_err(text: &str) -> String {
    match Netlist::from_json(text) {
        Err(NetlistError::Json(e)) => {
            assert!(!e.message().is_empty());
            assert_eq!(e.to_string(), e.message());
            e.message().to_string()
        }
        other => panic!("expected a Json error for {text:?}, got {other:?}"),
    }
}

#[test]
fn defaults_apply_only_to_absent_fields() {
    let nl = Netlist::from_json(r#"{"top":"t","modules":{}}"#).unwrap();
    assert_eq!(nl.format, "HNL");
    assert_eq!(nl.version, gate_netlist_format::netlist::SCHEMA_VERSION);
    assert_eq!(nl.level, Level::Generic);
    let nl = Netlist::from_json(&doc(r#"{"t":{}}"#)).unwrap();
    let t = &nl.modules["t"];
    assert_eq!(t.name, "t");
    assert!(t.ports.is_empty() && t.nets.is_empty() && t.instances.is_empty());
    // null is a wrong type, never a default
    for text in [
        r#"{"format":null,"top":"t","modules":{}}"#,
        r#"{"version":null,"top":"t","modules":{}}"#,
        r#"{"level":null,"top":"t","modules":{}}"#,
        &doc(r#"{"t":{"ports":null}}"#),
        &doc(r#"{"t":{"nets":null}}"#),
        &doc(r#"{"t":{"instances":null}}"#),
        &doc(r#"{"t":{"instances":[{"name":"g","type":"NOT","connections":null}]}}"#),
        &doc(r#"{"t":{"instances":[{"name":"g","type":"NOT","parameters":null}]}}"#),
    ] {
        json_err(text);
    }
}

#[test]
fn missing_required_fields_are_named() {
    assert!(json_err(r#"{"modules":{}}"#).contains("missing field `top`"));
    assert!(json_err(r#"{"top":"t"}"#).contains("missing field `modules`"));
    assert!(json_err(&doc(r#"{"t":{"instances":[{"type":"NOT"}]}}"#)).contains("`name`"));
    assert!(json_err(&doc(r#"{"t":{"instances":[{"name":"g"}]}}"#)).contains("`type`"));
}

#[test]
fn a_repeated_field_is_an_error_but_a_repeated_unknown_field_is_ignored() {
    assert!(json_err(r#"{"top":"t","top":"u","modules":{}}"#).contains("duplicate field `top`"));
    assert!(json_err(&doc(r#"{"t":{"ports":[],"ports":[]}}"#)).contains("duplicate field `ports`"));
    assert!(json_err(&doc(
        r#"{"t":{"ports":[{"name":"a","name":"b","dir":"input","width":1}]}}"#
    ))
    .contains("duplicate field `name`"));
    let nl = Netlist::from_json(
        r#"{"top":"t","extra":1,"extra":[1,{"x":null}],"modules":{"t":{"unknown":{"a":1},"unknown":2}}}"#,
    )
    .unwrap();
    assert_eq!(nl.modules.len(), 1);
}

#[test]
fn duplicate_keys_in_every_map_are_refused_and_the_key_is_escaped() {
    for text in [
        doc(r#"{"t":{},"t":{}}"#),
        doc(
            r#"{"t":{"instances":[{"name":"g","type":"NOT","connections":{"A":{"net":"a","bits":[0]},"A":{"net":"b","bits":[0]}}}]}}"#,
        ),
        doc(r#"{"t":{"instances":[{"name":"g","type":"NOT","parameters":{"k":1,"k":2}}]}}"#),
    ] {
        assert!(json_err(&text).contains("duplicate map key"), "{text}");
    }
    let e = json_err(&doc("{\"a\\nb\":{},\"a\\nb\":{}}"));
    assert!(e.contains("duplicate map key \"a\\u{a}b\""), "{e}");
}

#[test]
fn wrong_types_and_out_of_range_numbers_are_typed_errors() {
    let port = |p: &str| doc(&format!(r#"{{"t":{{"ports":[{p}]}}}}"#));
    for bad in [
        r#"{"name":"a","dir":"input","width":-1}"#,
        r#"{"name":"a","dir":"input","width":1.5}"#,
        r#"{"name":"a","dir":"input","width":4294967296}"#,
        r#"{"name":"a","dir":"input","width":18446744073709551615}"#,
        r#"{"name":"a","dir":"input","width":"1"}"#,
        r#"{"name":"a","dir":"input","width":null}"#,
        r#"{"name":"a","dir":"INPUT","width":1}"#,
        r#"{"name":"a","dir":7,"width":1}"#,
        r#"{"name":7,"dir":"input","width":1}"#,
        r#"[]"#,
        r#"7"#,
        r#""s""#,
    ] {
        json_err(&port(bad));
    }
    json_err(&doc(r#"[]"#));
    json_err(&doc(r#"{"t":[]}"#));
    json_err(&doc(r#"{"t":{"nets":{}}}"#));
    json_err(&doc(
        r#"{"t":{"instances":[{"name":"g","type":"NOT","connections":{"A":[]}}]}}"#,
    ));
    json_err(&doc(
        r#"{"t":{"instances":[{"name":"g","type":"NOT","connections":{"A":{"net":"a","bits":[-1]}}}]}}"#,
    ));
    json_err(&doc(
        r#"{"t":{"instances":[{"name":"g","type":"NOT","connections":{"A":{"net":"a","bits":{}}}}]}}"#,
    ));
    json_err(r#"{"level":"quantum","top":"t","modules":{}}"#);
    json_err(r#"{"level":3,"top":"t","modules":{}}"#);
    // the message that names an unknown level is sanitised
    let e = json_err("{\"level\":\"a\\u001b[31m\",\"top\":\"t\",\"modules\":{}}");
    assert!(!e.contains('\u{1b}'), "{e:?}");
    let e = json_err(&port("{\"name\":\"a\",\"dir\":\"x\\u001by\",\"width\":1}"));
    assert!(!e.contains('\u{1b}'), "{e:?}");
}

#[test]
fn number_spellings_the_old_reader_refused_are_still_refused() {
    // `-0` is a float spelling, in a parameter or a width; so are 1.0, 1e2.
    for lit in ["-0", "-0.0", "1.0", "1e2", "0E0"] {
        json_err(&doc(&format!(
            r#"{{"t":{{"nets":[{{"name":"n","width":{lit}}}]}}}}"#
        )));
    }
    // ... but `-0` inside a string, and numbers like -01 / -0.5 keep their
    // own (different) fates.
    let nl = Netlist::from_json(&doc(
        r#"{"t":{"nets":[{"name":"-0","width":1}],"instances":[{"name":"-0","type":"CONST_0","parameters":{"-0":"-0"}}]}}"#,
    ))
    .unwrap();
    assert_eq!(nl.modules["t"].nets[0].name, "-0");
    json_err(&doc(r#"{"t":{"nets":[{"name":"n","width":-01}]}}"#));
    json_err(&doc(r#"{"t":{"nets":[{"name":"n","width":-0.5}]}}"#));
}

#[test]
fn parameter_values_are_integers_or_short_strings_only() {
    let p = |v: &str| {
        doc(&format!(
            r#"{{"t":{{"instances":[{{"name":"g","type":"CONST_0","parameters":{{"k":{v}}}}}]}}}}"#
        ))
    };
    assert!(Netlist::from_json(&p("9223372036854775807")).is_ok());
    assert!(Netlist::from_json(&p("-9223372036854775808")).is_ok());
    assert!(json_err(&p("9223372036854775808")).contains("i64"));
    assert!(json_err(&p("true")).contains("integer or a string"));
    assert!(json_err(&p("null")).contains("integer or a string"));
    assert!(json_err(&p("[]")).contains("integer or a string"));
    assert!(json_err(&p("{}")).contains("integer or a string"));
    assert!(json_err(&p("1.5")).contains("integer or a string"));
    let long = "x".repeat(MAX_NAME_LEN + 1);
    assert!(json_err(&p(&format!("\"{long}\""))).contains("exceeds the limit"));
    assert!(Netlist::from_json(&p(&format!("\"{}\"", &long[1..]))).is_ok());
    let key = "k".repeat(MAX_NAME_LEN + 1);
    let text = doc(&format!(
        r#"{{"t":{{"instances":[{{"name":"g","type":"CONST_0","parameters":{{"{key}":1}}}}]}}}}"#
    ));
    assert!(json_err(&text).contains("parameter name"));
    let many = (0..=MAX_PARAMS_PER_INSTANCE)
        .map(|i| format!("\"p{i}\":1"))
        .collect::<Vec<_>>()
        .join(",");
    let text = doc(&format!(
        r#"{{"t":{{"instances":[{{"name":"g","type":"CONST_0","parameters":{{{many}}}}}]}}}}"#
    ));
    assert!(json_err(&text).contains("more than 64 parameters"));
}

#[test]
fn the_module_count_cap_is_enforced_while_reading() {
    let members = |n: usize| {
        (0..n)
            .map(|i| format!("\"m{i}\":{{}}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let ok = doc(&format!("{{{}}}", members(MAX_MODULES)));
    assert_eq!(Netlist::from_json(&ok).unwrap().modules.len(), MAX_MODULES);
    let too_many = doc(&format!("{{{}}}", members(MAX_MODULES + 1)));
    assert!(json_err(&too_many).contains("more than 4096 modules"));
}

#[test]
fn syntax_garbage_is_a_typed_error_never_a_panic() {
    for text in [
        "",
        " ",
        "{",
        "}",
        "{\"top\"",
        "{\"top\":}",
        "{\"top\":\"t\",}",
        "{\"top\":\"t\"} x",
        "{\"top\":\"\\ud800\",\"modules\":{}}",
        "{\"top\":\"\\x\",\"modules\":{}}",
        "{\"top\":\"a\u{1}\",\"modules\":{}}",
        "{\"top\":tru,\"modules\":{}}",
        "{'top':'t'}",
        "null",
        "[]",
        "123456789012345678901234567890",
        "{\"top\":\"t\",\"modules\":{},\"n\":99999999999999999999}",
    ] {
        match Netlist::from_json(text) {
            Err(NetlistError::Json(_)) => {}
            other => panic!("{text:?}: {other:?}"),
        }
    }
}

#[test]
fn nesting_and_size_limits_come_before_parsing() {
    // MAX_JSON_DEPTH + 1 levels of nesting in an ignored field.
    let deep = |n: usize| {
        format!(
            r#"{{"top":"t","x":{}0{},"modules":{{}}}}"#,
            "[".repeat(n),
            "]".repeat(n)
        )
    };
    assert!(Netlist::from_json(&deep(MAX_JSON_DEPTH - 1)).is_ok());
    assert!(matches!(
        Netlist::from_json(&deep(MAX_JSON_DEPTH)).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    // a million brackets: refused by the iterative scan, no stack used
    let bomb = format!("{}{}", "[".repeat(1 << 20), "]".repeat(1 << 20));
    assert!(matches!(
        Netlist::from_json(&bomb).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    // brackets inside strings do not count
    let s = format!(r#"{{"top":"{}","modules":{{}}}}"#, "[".repeat(100));
    assert!(Netlist::from_json(&s).is_ok());
    // depth wins over a `-0` that appears earlier in the text
    let both = format!(r#"{{"a":-0,"x":{}0{}}}"#, "[".repeat(30), "]".repeat(30));
    assert!(matches!(
        Netlist::from_json(&both).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    let big = format!(
        r#"{{"top":"{}","modules":{{}}}}"#,
        "x".repeat(MAX_JSON_BYTES)
    );
    assert!(matches!(
        Netlist::from_json(&big).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn escapes_in_the_input_decode_and_come_back_canonical() {
    let text = doc(r#"{"t\u00e9\/\"":{"nets":[{"name":"\ud83d\ude00\u0001","width":1}]}}"#);
    let nl = Netlist::from_json(&text).unwrap();
    let m = &nl.modules["té/\""];
    assert_eq!(m.nets[0].name, "😀\u{1}");
    let out = nl.to_json().unwrap();
    assert!(
        out.contains(r#""té/\"":"#) && out.contains(r#""name":"😀\u0001""#),
        "{out}"
    );
    assert_eq!(Netlist::from_json(&out).unwrap(), nl);
}

// ---------------------------------------------------------------------------
// The writer's limits (hand-built netlists only)
// ---------------------------------------------------------------------------

fn with_param(v: JsonValue) -> Netlist {
    let mut m = Module::new("t");
    let mut g = Instance::new("g", "CONST_0");
    g.parameters.insert("p".into(), v);
    m.instances.push(g);
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    nl
}

#[test]
fn a_number_json_cannot_spell_is_a_write_error_not_garbage() {
    for f in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let nl = with_param(JsonValue::from(f));
        let e = nl.to_json().unwrap_err();
        assert!(matches!(e, NetlistError::Json(_)), "{e}");
        assert!(nl.to_json_pretty().is_err());
    }
}

#[test]
fn a_hand_built_value_nested_beyond_the_writer_limit_is_a_write_error() {
    let mut v = JsonValue::Null;
    for _ in 0..200 {
        v = JsonValue::Array(vec![v]);
    }
    assert!(matches!(
        with_param(v).to_json().unwrap_err(),
        NetlistError::Json(_)
    ));
    // 100 levels is fine
    let mut v = JsonValue::Null;
    for _ in 0..100 {
        v = JsonValue::Array(vec![v]);
    }
    assert!(with_param(v).to_json().is_ok());
}

#[test]
fn a_float_parameter_is_a_write_error_wherever_it_sits() {
    // `serde_json` wrote `1e+22` where Rust writes `10000000000000000000000`,
    // so there is no byte-identical spelling; the writer refuses instead.
    // (Floats never reach a netlist through the reader or `validate`.)
    for v in [
        json!(1.0),
        json!(2.5),
        json!(1e22),
        json!([1, [2, 2.5]]),
        json!({"a": {"b": [1.0]}}),
    ] {
        let nl = with_param(v);
        assert!(matches!(nl.to_json().unwrap_err(), NetlistError::Json(_)));
        assert!(nl.to_json_pretty().is_err());
    }
    // integers, big unsigned integers, strings, bools, null still write
    let out = with_param(json!([1, -2, 18446744073709551615u64, "s", true, null]))
        .to_json()
        .unwrap();
    assert!(
        out.contains("[1,-2,18446744073709551615,\"s\",true,null]"),
        "{out}"
    );
}

#[test]
fn a_hand_built_object_with_a_duplicate_key_is_a_write_error() {
    let dup = JsonValue::Object(vec![
        ("a".to_string(), JsonValue::from(1)),
        ("b".to_string(), JsonValue::from(2)),
        ("a".to_string(), JsonValue::from(3)),
    ]);
    let nl = with_param(JsonValue::Array(vec![dup.clone()]));
    assert!(matches!(nl.to_json().unwrap_err(), NetlistError::Json(_)));
    assert!(nl.to_json_pretty().is_err());
    // distinct keys are fine, and come out sorted
    let ok = JsonValue::Object(vec![
        ("b".to_string(), JsonValue::from(2)),
        ("a".to_string(), JsonValue::from(1)),
    ]);
    let out = with_param(ok).to_json().unwrap();
    assert!(out.contains(r#"{"a":1,"b":2}"#), "{out}");
}

#[test]
fn a_non_canonical_unsigned_integer_that_fits_i64_is_an_integer_parameter() {
    use gate_netlist_format::JsonNumber;
    let small = JsonValue::Number(JsonNumber::UInteger(5));
    let nl = with_param(small);
    assert!(nl.validate().errors.iter().all(|e| !e.starts_with("LIMIT")));
    assert!(nl.to_json().unwrap().contains(r#""p":5"#));
    // above i64::MAX it is not an i64 parameter
    let big = JsonValue::Number(JsonNumber::UInteger(i64::MAX as u64 + 1));
    assert!(with_param(big)
        .validate()
        .errors
        .iter()
        .any(|e| e.starts_with("LIMIT")));
}

#[test]
fn a_document_of_too_many_containers_is_refused_before_the_tree_is_built() {
    let cap = MAX_JSON_CONTAINERS;
    // `cap` containers in total: the top-level object, `modules`, then arrays
    let junk = |n: usize| {
        format!(
            r#"{{"top":"t","x":[{}],"modules":{{}}}}"#,
            vec!["[]"; n].join(",")
        )
    };
    // top object + x + modules = 3 containers, plus n inner arrays
    assert!(Netlist::from_json(&junk(cap - 3)).is_ok());
    match Netlist::from_json(&junk(cap - 2)).unwrap_err() {
        NetlistError::LimitExceeded(m) => assert!(m.contains("arrays and objects"), "{m}"),
        other => panic!("{other:?}"),
    }
    // brackets inside strings do not count
    let s = format!(r#"{{"top":"{}","modules":{{}}}}"#, "[{".repeat(cap));
    assert!(s.len() < MAX_JSON_BYTES);
    assert!(Netlist::from_json(&s).is_ok());
}

#[test]
fn number_signs_after_an_exponent_are_not_a_negative_zero() {
    // only a bare `-0` is the refused spelling; every other message must
    // not mention it
    for (lit, bare) in [
        ("-0", true),
        ("1e-0", false),
        ("1E-0", false),
        ("1e-00", false),
        ("-0.5", false),
        ("0", false),
        ("-0e-0", false),
    ] {
        let text = doc(&format!(
            r#"{{"t":{{"nets":[{{"name":"n","width":{lit}}}]}}}}"#
        ));
        match Netlist::from_json(&text) {
            Err(NetlistError::Json(e)) => {
                assert_eq!(e.message().contains("`-0`"), bare, "{lit}: {e}");
            }
            other => {
                // `0` is a valid integer but width 0 is a limit/validation
                // matter; it must at least not be the `-0` refusal
                assert!(!bare, "{lit}: {other:?}");
            }
        }
    }
    // ... and in an ignored field `1e-0` is read as a float and ignored, `-0` is refused
    assert!(Netlist::from_json(r#"{"top":"t","x":1e-0,"modules":{}}"#).is_ok());
    assert!(Netlist::from_json(r#"{"top":"t","x":1E-0,"modules":{}}"#).is_ok());
    assert!(Netlist::from_json(r#"{"top":"t","x":-0.5,"modules":{}}"#).is_ok());
    assert!(Netlist::from_json(r#"{"top":"t","x":0,"modules":{}}"#).is_ok());
    assert!(Netlist::from_json(r#"{"top":"t","x":-0,"modules":{}}"#).is_err());
}

#[test]
fn deliberate_strictness_over_the_serde_reader() {
    // (a) an enum spelled as a single-key object, which serde accepted
    for text in [
        r#"{"top":"t","level":{"mixed":null},"modules":{}}"#,
        &doc(r#"{"t":{"ports":[{"name":"p","dir":{"input":null},"width":1}]}}"#),
    ] {
        json_err(text);
    }
    // (b) a float outside the f64 range in an ignored field
    json_err(r#"{"top":"t","x":1e400,"modules":{}}"#);
    json_err(r#"{"top":"t","x":-1e400,"modules":{}}"#);
    // (c) an integer below i64::MIN in an ignored field (-2^63 itself is fine)
    json_err(r#"{"top":"t","x":-9223372036854775809,"modules":{}}"#);
    assert!(Netlist::from_json(r#"{"top":"t","x":-9223372036854775808,"modules":{}}"#).is_ok());
    // and the in-range neighbours of (b) and (c) still load
    assert!(Netlist::from_json(r#"{"top":"t","x":1e308,"modules":{}}"#).is_ok());
}

#[test]
fn nested_values_write_pretty_with_sorted_members() {
    let out = with_param(json!([false, true, null, {"b": {}, "a": []}]))
        .to_json_pretty()
        .unwrap();
    assert!(out.contains("false,\n"), "{out}");
    assert!(out.contains("\"a\": [],\n"), "{out}");
}

#[test]
fn every_level_and_direction_spelling_round_trips() {
    for (level, word) in [
        (Level::Generic, "generic"),
        (Level::Stdcell, "stdcell"),
        (Level::Mixed, "mixed"),
    ] {
        let text = format!(r#"{{"level":"{word}","top":"t","modules":{{}}}}"#);
        let nl = Netlist::from_json(&text).unwrap();
        assert_eq!(nl.level, level);
        assert!(nl
            .to_json()
            .unwrap()
            .contains(&format!(r#""level":"{word}""#)));
    }
    for (dir, word) in [
        (Direction::Input, "input"),
        (Direction::Output, "output"),
        (Direction::Inout, "inout"),
    ] {
        let text = doc(&format!(
            r#"{{"t":{{"ports":[{{"name":"p","dir":"{word}","width":1}}]}}}}"#
        ));
        let nl = Netlist::from_json(&text).unwrap();
        assert_eq!(nl.modules["t"].ports[0].direction, dir);
        assert!(nl
            .to_json()
            .unwrap()
            .contains(&format!(r#""dir":"{word}""#)));
    }
}
