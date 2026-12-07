//! CWE-502 (Deserialization of Untrusted Data): truncated, deeply nested,
//! duplicate-key and otherwise hostile JSON. The deserializer is serde with
//! derived impls on plain data types: no code, type names or callbacks come
//! from the document, so the only risks are malformed shape and resource use.

use gate_netlist_format::{Netlist, NetlistError};

const DOC: &str = r#"{"format":"HNL","version":"0.1.0","level":"generic","top":"t","modules":{
  "t":{"ports":[{"name":"a","dir":"input","width":1},{"name":"y","dir":"output","width":1}],
       "nets":[],"instances":[{"name":"g","type":"BUF",
         "connections":{"A":{"net":"a","bits":[0]},"Y":{"net":"y","bits":[0]}},
         "parameters":{"p":[1,2,{"q":null}]}}]}}}"#;

#[test]
fn cwe502_every_truncation_of_a_valid_document_is_a_clean_error() {
    assert!(Netlist::from_json(DOC).is_ok());
    // Cut at every byte boundary (the document is ASCII, so every index is a
    // char boundary). Every strict prefix is invalid JSON.
    for n in 0..DOC.len() {
        let e = Netlist::from_json(&DOC[..n]).unwrap_err();
        assert!(
            matches!(e, NetlistError::Json(_)),
            "prefix of {n} bytes: {e}"
        );
    }
}

#[test]
fn cwe502_trailing_garbage_is_rejected() {
    for tail in ["x", "{}", ",", "]", "\0", "}}"] {
        let text = format!("{DOC}{tail}");
        assert!(Netlist::from_json(&text).is_err(), "tail {tail:?}");
    }
}

#[test]
fn cwe502_deep_nesting_hits_the_parser_recursion_limit_not_the_stack() {
    // Nesting deeper than MAX_JSON_DEPTH (24) is refused by an iterative
    // pre-scan before the (recursive) parser runs, so the parser's native
    // stack use is bounded whatever stack the caller has; serde_json's own
    // 128-level limit is the second line of defence. Test depths well beyond
    // both, in every position a hostile document can nest things:
    // the parameters value, an unknown field, and the document root.
    for depth in [129usize, 1_000, 100_000, 1_000_000] {
        let open = "[".repeat(depth);
        let close = "]".repeat(depth);
        let in_params = DOC.replace(r#""p":[1,2,{"q":null}]"#, &format!(r#""p":{open}{close}"#));
        let e = Netlist::from_json(&in_params).unwrap_err();
        assert!(
            matches!(e, NetlistError::LimitExceeded(_)),
            "depth {depth}: {e}"
        );

        let in_unknown = DOC.replace(
            r#""top":"t""#,
            &format!(r#""top":"t","junk":{open}{close}"#),
        );
        // Unknown fields are skipped by serde_json with an *iterative* skipper
        // (no recursion, nothing retained), so arbitrarily deep junk there is
        // accepted without stack or heap growth. Either outcome is fine; what
        // matters is that it returns instead of overflowing the stack.
        let _ = Netlist::from_json(&in_unknown);

        let objs = "{\"a\":".repeat(depth);
        let root = format!("{objs}0{}", "}".repeat(depth));
        assert!(
            Netlist::from_json(&root).is_err(),
            "object nesting, depth {depth}"
        );

        // unterminated: still an error, still no stack overflow
        assert!(Netlist::from_json(&open).is_err());
    }
}

#[test]
fn cwe502_nesting_just_inside_the_limit_is_accepted_and_bounded() {
    // The deepest parameter value that fits under MAX_JSON_DEPTH (24; the
    // document itself uses 6 levels before the value); the parsed value is
    // then cloned per flattened copy, which the byte budget charges (see the
    // CWE-400 tests), so even legal nesting cannot amplify without bound.
    let open = "[".repeat(18);
    let close = "]".repeat(18);
    let text = DOC.replace(r#""p":[1,2,{"q":null}]"#, &format!(r#""p":{open}{close}"#));
    let nl = Netlist::from_json(&text).unwrap();
    assert!(nl.flatten().is_ok());
    // one level more is refused
    let open = "[".repeat(19);
    let close = "]".repeat(19);
    let text = DOC.replace(r#""p":[1,2,{"q":null}]"#, &format!(r#""p":{open}{close}"#));
    assert!(matches!(
        Netlist::from_json(&text).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn cwe502_duplicate_struct_fields_are_rejected() {
    for text in [
        r#"{"format":"HNL","format":"HNL","top":"t","modules":{}}"#,
        r#"{"format":"HNL","top":"t","top":"u","modules":{}}"#,
        r#"{"format":"HNL","top":"t","modules":{},"modules":{}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[],"ports":[]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"nets":[],"nets":[]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[{"name":"a","name":"b","dir":"input","width":1}]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":1,"width":2}]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"instances":[{"name":"g","type":"BUF","type":"NOT"}]}}}"#,
    ] {
        let e = Netlist::from_json(text).unwrap_err();
        assert!(matches!(e, NetlistError::Json(_)), "{text}: {e}");
        assert!(e.to_string().contains("duplicate"), "{e}");
    }
}

#[test]
fn cwe502_436_duplicate_map_keys_are_rejected_in_every_map() {
    // Two readers disagreeing about which duplicate wins would let a hostile
    // file show a reviewer one module and give the tools another (CWE-436).
    // Every map is strict: module names, pin connections, and parameter
    // objects at any depth.
    let module = r#"{"ports":[],"nets":[],"instances":[]}"#;
    let docs = [
        // modules
        format!(r#"{{"format":"HNL","top":"t","modules":{{"t":{module},"t":{module}}}}}"#),
        // connections
        r#"{"format":"HNL","top":"t","modules":{"t":{"instances":[{"name":"g","type":"BUF","connections":{"A":{"net":"x","bits":[0]},"A":{"net":"y","bits":[0]}}}]}}}"#.to_string(),
        // parameters, top level
        r#"{"format":"HNL","top":"t","modules":{"t":{"instances":[{"name":"g","type":"BUF","parameters":{"k":1,"k":2}}]}}}"#.to_string(),
        // parameters, nested object and object inside an array
        r#"{"format":"HNL","top":"t","modules":{"t":{"instances":[{"name":"g","type":"BUF","parameters":{"k":{"a":1,"a":2}}}]}}}"#.to_string(),
        r#"{"format":"HNL","top":"t","modules":{"t":{"instances":[{"name":"g","type":"BUF","parameters":{"k":[{"a":1,"a":2}]}}]}}}"#.to_string(),
    ];
    for d in &docs {
        let e = Netlist::from_json(d).unwrap_err();
        assert!(matches!(e, NetlistError::Json(_)), "{d}: {e}");
        assert!(e.to_string().contains("duplicate map key"), "{e}");
    }
}

#[test]
fn cwe502_436_duplicate_key_error_names_the_key_escaped() {
    let d = r#"{"format":"HNL","top":"t","modules":{"a\nb\u001b[31m":{},"a\nb\u001b[31m":{}}}"#;
    let e = Netlist::from_json(d).unwrap_err().to_string();
    assert!(e.contains("duplicate map key"), "{e}");
    // OBSERVED: the key is shown escaped, never raw
    assert!(!e.contains('\n') && !e.contains('\u{1b}'), "{e:?}");
    assert!(e.contains("a\\u{a}b"), "{e}");
}

#[test]
fn cwe502_436_distinct_keys_still_round_trip() {
    let text = r#"{"format":"HNL","version":"0.1.0","level":"generic","top":"t","modules":{
        "t":{"ports":[{"name":"a","dir":"input","width":1},{"name":"y","dir":"output","width":1}],
             "nets":[],"instances":[{"name":"g","type":"BUF",
               "connections":{"A":{"net":"a","bits":[0]},"Y":{"net":"y","bits":[0]}},
               "parameters":{"k":{"a":1,"b":[{"c":null,"d":2.5,"e":"s","f":true,"g":-3}]},"j":18446744073709551615}}]},
        "u":{"ports":[],"nets":[],"instances":[]}}}"#;
    let nl = Netlist::from_json(text).unwrap();
    assert_eq!(nl.modules.len(), 2);
    assert!(nl.validate().ok());
    let back = Netlist::from_json(&nl.to_json().unwrap()).unwrap();
    assert_eq!(back, nl);
    assert_eq!(
        nl.modules["t"].instances[0].parameters["j"],
        serde_json::json!(18446744073709551615u64)
    );
}

#[test]
fn cwe502_json_is_data_only_no_type_names_or_callbacks() {
    // Typical object-injection payloads are just unknown fields / strings.
    let text = r##"{"format":"HNL","top":"t","modules":{},
        "@type":"java.lang.Runtime","$ref":"#","__proto__":{"polluted":true},
        "constructor":{"prototype":{}}}"##;
    let nl = Netlist::from_json(text).unwrap();
    assert!(nl.modules.is_empty());
    // As parameter values they are inert JSON.
    let text = DOC.replace(
        r#""q":null"#,
        r#""__proto__":{"x":1},"$type":"System.Diagnostics.Process""#,
    );
    assert!(Netlist::from_json(&text).is_ok());
}

#[test]
fn cwe502_invalid_utf8_and_control_characters() {
    // `from_json` takes &str, so invalid UTF-8 cannot reach it; lossy
    // conversion (what a careful caller does) yields U+FFFD which is just a
    // name character.
    let bytes = b"{\"format\":\"HNL\",\"top\":\"\xff\xfe\",\"modules\":{}}";
    let s = String::from_utf8_lossy(bytes);
    let nl = Netlist::from_json(&s).unwrap();
    assert!(!nl.validate().ok()); // top does not exist
    for text in [
        "{\"format\":\"HNL\",\"top\":\"a\u{0}b\",\"modules\":{}}",
        "\u{feff}{}",
    ] {
        let _ = Netlist::from_json(text); // must not panic
    }
    assert!(Netlist::from_json("{\"format\":\"HNL\",\"top\":\"t\n\",\"modules\":{}}").is_err());
}

#[test]
fn cwe502_huge_numbers_and_exotic_literals() {
    for lit in [
        "1e999", "-1e999", "NaN", "Infinity", "0x10", "01", "1.", ".5", "+1",
    ] {
        let text = DOC.replace(r#""width":1}"#, &format!(r#""width":{lit}}}"#));
        assert!(Netlist::from_json(&text).is_err(), "{lit}");
    }
}
