//! `Hir::from_json` takes untrusted text. These tests attack it.

use hdl_ir::expr::{Expr, LitValue};
use hdl_ir::hir::HirError;
use hdl_ir::{
    Hir, Level, Module, NetKind, Stmt, Ty, MAX_JSON_BYTES, MAX_JSON_COMMAS, MAX_JSON_CONTAINERS,
    MAX_JSON_DEPTH,
};

const SINK: &str = include_str!("golden/sink.compact.json");

/// The message of the JSON error that `text` must produce.
fn refusal(text: &str) -> String {
    match Hir::from_json(text) {
        Err(HirError::Json(e)) => {
            assert!(e.message().len() < 200, "unbounded message: {e}");
            e.to_string()
        }
        other => panic!("expected a JSON error for {text:.200}, got {other:?}"),
    }
}

/// A document whose only module is `{"name":"m", <members>}`.
fn with_module(members: &str) -> String {
    format!(r#"{{"top":"m","modules":{{"m":{{"name":"m",{members}}}}}}}"#)
}

/// A document with one continuous assignment whose right side is `rhs`.
fn with_expr(rhs: &str) -> String {
    with_module(&format!(
        r#""cont_assigns":[{{"target":{{"kind":"net_ref","name":"y"}},"rhs":{rhs}}}]"#
    ))
}

fn with_stmt(stmt: &str) -> String {
    with_module(&format!(
        r#""processes":[{{"body":[{stmt}],"is_initial":false}}]"#
    ))
}

fn read_rhs(rhs: &str) -> Expr {
    let hir = Hir::from_json(&with_expr(rhs)).unwrap_or_else(|e| panic!("{rhs}: {e}"));
    hir.modules["m"].cont_assigns[0].rhs.clone()
}

fn read_value(value: &str) -> LitValue {
    match read_rhs(&format!(
        r#"{{"kind":"lit","value":{value},"type":{{"kind":"bit"}}}}"#
    )) {
        Expr::Lit { value, .. } => value,
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

/// `n` nested unary operators around a net reference. The document nests
/// `n + 5` deep: root, modules, module, cont_assigns, assignment, then `n + 1`
/// expression objects.
fn deep(n: usize) -> String {
    let open = r#"{"kind":"unary","op":"NOT","operand":"#.repeat(n);
    with_expr(&format!(
        r#"{open}{{"kind":"net_ref","name":"a"}}{}"#,
        "}".repeat(n)
    ))
}

#[test]
fn nesting_is_limited_and_the_limit_fits_a_small_stack() {
    let at_limit = deep(MAX_JSON_DEPTH - 6);
    let past = deep(MAX_JSON_DEPTH - 5);
    // Reading, writing, comparing and dropping the deepest accepted document
    // on a thread with half the default test stack.
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let hir = Hir::from_json(&at_limit).expect("at the limit");
            assert_eq!(Hir::from_json(&hir.to_json().unwrap()).unwrap(), hir);
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(refusal(&past).contains("recursion limit"));
    for open in ["[", "{\"a\":"] {
        assert!(refusal(&open.repeat(1_000_000)).contains("recursion limit"));
    }
}

#[test]
fn deeply_nested_statements_and_types_are_read_on_a_small_stack() {
    let n = MAX_JSON_DEPTH - 8;
    // Each `while` costs two levels (its object and its body array).
    let loops = r#"{"kind":"while","cond":{"kind":"net_ref","name":"a"},"body":["#.repeat(n / 2);
    let stmts = with_stmt(&format!("{loops}{}", "]}".repeat(n / 2)));
    let open = r#"{"kind":"array","size":1,"element":"#.repeat(n);
    let types = with_module(&format!(
        r#""nets":[{{"name":"n","type":{open}{{"kind":"bit"}}{}}}]"#,
        "}".repeat(n)
    ));
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            for text in [stmts, types] {
                let hir = Hir::from_json(&text).unwrap();
                assert_eq!(Hir::from_json(&hir.to_json().unwrap()).unwrap(), hir);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn documents_past_the_byte_limit_are_refused_unread() {
    let text = " ".repeat(MAX_JSON_BYTES + 1);
    assert!(refusal(&text).contains("longer than"));
    let mut ok = String::from(r#"{"top":"t"}"#);
    ok.push_str(&" ".repeat(MAX_JSON_BYTES - ok.len()));
    assert!(Hir::from_json(&ok).is_ok());
}

#[test]
fn too_many_containers_are_refused_even_in_ignored_fields() {
    // The root object and the array under `x` are two containers.
    let doc = |n: usize| format!(r#"{{"top":"t","x":[{}]}}"#, vec!["{}"; n].join(","));
    assert!(Hir::from_json(&doc(MAX_JSON_CONTAINERS - 2)).is_ok());
    assert!(refusal(&doc(MAX_JSON_CONTAINERS - 1)).contains("arrays and objects"));
}

#[test]
fn too_many_values_in_one_array_are_refused() {
    // One comma after `"t"`; an `n`-element array has `n - 1`.
    let doc = |n: usize| format!(r#"{{"top":"t","x":[{}]}}"#, vec!["0"; n].join(","));
    assert!(Hir::from_json(&doc(MAX_JSON_COMMAS)).is_ok());
    assert!(refusal(&doc(MAX_JSON_COMMAS + 1)).contains("commas"));
}

#[test]
fn brackets_and_commas_inside_strings_are_not_counted() {
    let name = "[{,-0\\\"".repeat(MAX_JSON_COMMAS / 2);
    assert!(Hir::from_json(&format!(r#"{{"top":"{name}"}}"#)).is_ok());
}

// ---------------------------------------------------------------------------
// Shape
// ---------------------------------------------------------------------------

#[test]
fn every_truncation_is_an_error_not_a_panic() {
    for end in (0..SINK.len()).filter(|i| SINK.is_char_boundary(*i)) {
        assert!(Hir::from_json(&SINK[..end]).is_err(), "prefix {end}");
    }
}

#[test]
fn trailing_data_and_non_objects_are_refused() {
    for text in [
        r#"{"top":"t"} x"#,
        r#"{"top":"t"}{}"#,
        "\u{feff}{\"top\":\"t\"}",
        "",
        "null",
        "0",
        "\"HIR\"",
        // serde's derived readers also took a struct spelled as an array.
        r#"["HIR","0.1.0","t",{},{}]"#,
    ] {
        refusal(text);
    }
}

#[test]
fn duplicate_known_fields_and_map_keys_are_refused() {
    let net = r#"{"kind":"net_ref","name":"a"}"#;
    for text in [
        r#"{"top":"a","top":"b"}"#.to_string(),
        r#"{"top":"a","modules":{},"modules":{}}"#.to_string(),
        r#"{"top":"a","format":"HIR","format":"XYZ"}"#.to_string(),
        r#"{"top":"a","modules":{"m":{"name":"m"},"m":{"name":"n"}}}"#.to_string(),
        r#"{"top":"a","libraries":{"l":{"name":"l","modules":{}},"l":{"name":"l","modules":{}}}}"#
            .to_string(),
        with_module(r#""name":"other""#),
        with_module(&format!(
            r#""instances":[{{"name":"i","module":"m","connections":{{"p":{net},"p":{net}}}}}]"#
        )),
        with_expr(r#"{"kind":"net_ref","kind":"port_ref","name":"a"}"#),
        with_expr(r#"{"kind":"net_ref","name":"a","name":"b"}"#),
        with_stmt(r#"{"kind":"null","kind":"null"}"#),
    ] {
        assert!(refusal(&text).contains("duplicate"), "{text}");
    }
}

#[test]
fn unknown_fields_are_ignored_as_serde_ignored_them() {
    let plain = Hir::from_json(&with_expr(r#"{"kind":"net_ref","name":"a"}"#)).unwrap();
    for text in [
        with_expr(r#"{"kind":"net_ref","name":"a","x":1,"x":[{}]}"#),
        // `width` means nothing to `net_ref`, so it may even repeat.
        with_expr(r#"{"width":1,"kind":"net_ref","name":"a","width":2}"#),
        with_expr(r#"{"kind":"net_ref","name":"a"}"#).replacen('{', r#"{"extra":null,"#, 1),
    ] {
        assert_eq!(Hir::from_json(&text).unwrap(), plain, "{text}");
    }
}

#[test]
fn wrong_types_are_refused() {
    for text in [
        r#"{"top":1}"#,
        r#"{"top":null}"#,
        r#"{"top":"t","format":null}"#,
        r#"{"top":"t","version":1}"#,
        r#"{"top":"t","modules":[]}"#,
        r#"{"top":"t","modules":null}"#,
        r#"{"top":"t","modules":{"m":null}}"#,
        r#"{"top":"t","libraries":{"l":{"name":"l"}}}"#,
        r#"{"top":"t","provenance":{}}"#,
        r#"{"top":"t","provenance":{"lang":"cobol"}}"#,
        r#"{"top":"t","provenance":{"lang":"vhdl","location":{"file":"f","line":1}}}"#,
    ] {
        refusal(text);
    }
    for members in [
        r#""ports":{}"#,
        r#""ports":null"#,
        r#""ports":[{"name":"a","type":{"kind":"bit"}}]"#,
        r#""ports":[{"name":"a","type":"bit","direction":"in"}]"#,
        r#""ports":[{"name":"a","type":{"kind":"bit"},"direction":"sideways"}]"#,
        r#""ports":[{"name":"a","type":{"kind":"bit"},"direction":{"in":null}}]"#,
        r#""nets":[{"name":"a","type":{"kind":"bit"},"kind":null}]"#,
        r#""level":1"#,
        r#""processes":[{"body":[],"is_initial":0}]"#,
        r#""processes":[{"is_initial":false}]"#,
        r#""instances":[{"name":"i","module":"m","connections":[]}]"#,
    ] {
        refusal(&with_module(members));
    }
    for rhs in [
        "null",
        r#""a""#,
        "{}",
        r#"{"kind":"frobnicate"}"#,
        r#"{"kind":null}"#,
        // serde also accepted the variant's index as the tag.
        r#"{"kind":1,"name":"a"}"#,
        r#"{"kind":"net_ref"}"#,
        r#"{"kind":"net_ref","name":["a"]}"#,
        r#"{"kind":"concat"}"#,
        r#"{"kind":"fun_call","name":"f","args":null}"#,
        r#"{"kind":"slice","base":{"kind":"net_ref","name":"a"},"msb":4294967296,"lsb":0}"#,
        r#"{"kind":"slice","base":{"kind":"net_ref","name":"a"},"msb":-1,"lsb":0}"#,
        r#"{"kind":"slice","base":{"kind":"net_ref","name":"a"},"msb":1.0,"lsb":0}"#,
        r#"{"kind":"lit","value":null,"type":{"kind":"bit"}}"#,
        r#"{"kind":"lit","value":{},"type":{"kind":"bit"}}"#,
        r#"{"kind":"lit","value":[256],"type":{"kind":"bit"}}"#,
        r#"{"kind":"lit","value":[-1],"type":{"kind":"bit"}}"#,
        r#"{"kind":"lit","value":["1"],"type":{"kind":"bit"}}"#,
        r#"{"kind":"lit","value":0,"type":{"kind":"vec"}}"#,
        r#"{"kind":"lit","value":0,"type":{"kind":"array","size":1}}"#,
        r#"{"kind":"lit","value":0,"type":{"kind":"record","fields":[{"name":"f"}]}}"#,
        r#"{"kind":"lit","value":0,"type":{"kind":"trit"}}"#,
    ] {
        refusal(&with_expr(rhs));
    }
    for stmt in [
        r#"{"kind":"goto"}"#,
        r#"{"kind":"if","cond":{"kind":"net_ref","name":"a"}}"#,
        r#"{"kind":"case","expr":{"kind":"net_ref","name":"a"}}"#,
        r#"{"kind":"disable"}"#,
        r#"{"kind":"forever","body":{}}"#,
    ] {
        refusal(&with_stmt(stmt));
    }
}

#[test]
fn an_unknown_variant_is_quoted_briefly() {
    let long = "x".repeat(100_000);
    assert!(refusal(&with_expr(&format!(r#"{{"kind":"{long}"}}"#))).contains("unknown variant"));
}

// ---------------------------------------------------------------------------
// Defaults, null, numbers
// ---------------------------------------------------------------------------

#[test]
fn absent_fields_take_their_defaults() {
    let hir = Hir::from_json(r#"{"top":"t"}"#).unwrap();
    assert_eq!(hir, Hir::new("t"));
    let hir = Hir::from_json(&with_module(
        r#""nets":[{"name":"n","type":{"kind":"bit"}}]"#,
    ))
    .unwrap();
    assert_eq!(hir.modules["m"].nets[0].kind, NetKind::Signal);
    assert_eq!(hir.modules["m"].level, Level::Behavioral);
    let a = r#"{"kind":"net_ref","name":"a"}"#;
    let body = |stmt: String| {
        let hir = Hir::from_json(&with_stmt(&stmt)).unwrap();
        hir.modules["m"].processes[0].body[0].clone()
    };
    assert!(matches!(
        body(format!(r#"{{"kind":"assert","cond":{a}}}"#)),
        Stmt::Assert { severity, .. } if severity == "error"
    ));
    assert!(matches!(
        body(format!(r#"{{"kind":"report","message":{a}}}"#)),
        Stmt::Report { severity, .. } if severity == "note"
    ));
    assert!(matches!(
        body(format!(r#"{{"kind":"case","expr":{a},"items":[]}}"#)),
        Stmt::Case { case_kind, default: None, .. } if case_kind.is_empty()
    ));
    assert!(matches!(
        body(format!(r#"{{"kind":"if","cond":{a},"then_branch":[]}}"#)),
        Stmt::If { else_branch, .. } if else_branch.is_empty()
    ));
    assert!(matches!(
        body(r#"{"kind":"wait"}"#.to_string()),
        Stmt::Wait { on, until: None, for_: None, .. } if on.is_empty()
    ));
}

#[test]
fn null_is_none_for_every_optional_field() {
    let a = r#"{"kind":"net_ref","name":"a","provenance":null}"#;
    for stmt in [
        format!(r#"{{"kind":"blocking","target":{a},"rhs":{a},"delay":null}}"#),
        format!(r#"{{"kind":"case","expr":{a},"items":[],"default":null}}"#),
        r#"{"kind":"wait","until":null,"for":null,"provenance":null}"#.to_string(),
        r#"{"kind":"return","value":null}"#.to_string(),
        format!(r#"{{"kind":"assert","cond":{a},"message":null}}"#),
    ] {
        let hir = Hir::from_json(&with_stmt(&stmt)).unwrap();
        assert!(!hir.to_json().unwrap().contains("null,"), "{stmt}");
        assert!(!hir.to_json().unwrap().contains(":null"), "{stmt}");
    }
    let hir =
        Hir::from_json(r#"{"top":"t","provenance":{"lang":"unknown","location":null}}"#).unwrap();
    assert!(hir.provenance.unwrap().location.is_none());
}

#[test]
fn literal_values_follow_the_untagged_order() {
    assert_eq!(read_value("9223372036854775807"), LitValue::Int(i64::MAX));
    assert_eq!(read_value("-9223372036854775808"), LitValue::Int(i64::MIN));
    assert_eq!(
        read_value("9223372036854775808"),
        LitValue::Float(9_223_372_036_854_775_808.0)
    );
    assert_eq!(read_value("1.0"), LitValue::Float(1.0));
    assert_eq!(read_value("1e-0"), LitValue::Float(1.0));
    assert_eq!(read_value("-0.0"), LitValue::Float(-0.0));
    assert_eq!(read_value("true"), LitValue::Bool(true));
    assert_eq!(read_value(r#""1""#), LitValue::Str("1".into()));
    assert_eq!(read_value("[]"), LitValue::Bits(vec![]));
    assert_eq!(read_value("[0,255]"), LitValue::Bits(vec![0, 255]));
}

#[test]
fn numbers_no_reader_can_hold_are_refused() {
    for n in [
        "18446744073709551616",
        "-9223372036854775809",
        "1e400",
        "01",
        "1.",
        "+1",
        "NaN",
        "Infinity",
    ] {
        // Also inside a field nothing reads.
        refusal(&format!(r#"{{"top":"t","x":{n}}}"#));
    }
    for text in [
        r#"{"top":"t","x":-0}"#,
        r#"{"top":"t","x":[-0]}"#,
        r#"{"top":"t","x":-0"#,
    ] {
        assert!(refusal(text).contains("-0"));
    }
}

/// `serde` read these as floats; as literal values they are refused too.
#[test]
fn a_literal_outside_the_64_bit_range_is_refused() {
    for n in ["18446744073709551616", "-9223372036854775809"] {
        let lit = format!(r#"{{"kind":"lit","value":{n},"type":{{"kind":"bit"}}}}"#);
        assert!(refusal(&with_expr(&lit)).contains("InvalidNumber"), "{n}");
    }
}

#[test]
fn a_non_finite_float_is_written_as_null_and_not_read_back() {
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut hir = Hir::new("m");
        let mut m = Module::new("m");
        m.parameters.push(hdl_ir::Parameter {
            name: "p".into(),
            ty: Ty::Real,
            default: Expr::Lit {
                value: LitValue::Float(x),
                ty: Ty::Real,
                provenance: None,
            },
            provenance: None,
        });
        hir.modules.insert("m".into(), m);
        let text = hir.to_json().unwrap();
        assert!(text.contains(r#""value":null"#));
        refusal(&text);
    }
}

#[test]
fn bad_strings_are_refused() {
    for s in [r#""\ud800""#, r#""\x""#, "\"a\nb\"", r#""abc"#] {
        refusal(&format!(r#"{{"top":{s}}}"#));
    }
}

#[test]
fn format_and_version_are_still_checked_after_the_shape() {
    assert!(matches!(
        Hir::from_json(r#"{"format":"XYZ","top":"t"}"#),
        Err(HirError::BadFormat(f)) if f == "XYZ"
    ));
    assert!(matches!(
        Hir::from_json(r#"{"version":"9.0.0","top":"t"}"#),
        Err(HirError::VersionMismatch { .. })
    ));
    let text = Hir::from_json(r#"{"version":"0.7","top":"t"}"#).unwrap();
    assert_eq!(text.version, "0.7");
    let message = Hir::from_json("{").unwrap_err().to_string();
    assert!(message.starts_with("JSON error: json parse"), "{message}");
}
