//! The part map hand-off fails closed (#22282).
//!
//! `validate(def, Some(json))` checks a stylesheet against the parts a
//! layout exports, which moslayout hands over as JSON text. It used to read
//! that text leniently. An unparseable document or a missing `parts` array
//! became "no parts", so:
//! - every style part was reported `UnknownPart`, blaming a stylesheet that
//!   was fine;
//! - a stylesheet with no parts passed vacuously;
//! - a nameless part entry was dropped.
//!
//! Now a document that is not a well-formed part map is refused with
//! `MalformedPartMap`. Weaknesses covered:
//! - CWE-20 / CWE-1286: improper (syntactic) input validation;
//! - CWE-636: not failing securely;
//! - CWE-436: interpretation conflict (duplicate keys);
//! - CWE-674: deep nesting must not overflow the stack.

use mosstyle_compiler::{unmatched_parts, validate, CompileError, ErrorKind, StyleDef};

const LAYOUT: &str =
    "layout Card {\n  Box [ root ] {\n    Text [ title ] ( content: \"hi\" )\n  }\n}\n";
const STYLE: &str = "style Card {\n  part root {\n    background : \"red\" ;\n  }\n  part title {\n    color : \"blue\" ;\n  }\n}\n";
const EMPTY_STYLE: &str = "style Card {\n}\n";

fn part_map() -> String {
    moslayout_compiler::compile(LAYOUT, None)
        .expect("the layout compiles")
        .part_map_json
}

fn style(source: &str) -> StyleDef {
    mosstyle_compiler::compile(source, None)
        .unwrap_or_else(|e| panic!("style compiles: {e:?}"))
        .def
}

fn malformed(errors: &[CompileError]) -> bool {
    errors.iter().any(|e| e.kind == ErrorKind::MalformedPartMap)
}

/// Documents that are not a moslayout part map, each with its defect.
fn corpus() -> Vec<(&'static str, String)> {
    let real = part_map();
    vec![
        ("empty", String::new()),
        ("not JSON", "parts: root".into()),
        ("null", "null".into()),
        ("array", "[]".into()),
        ("empty object", "{}".into()),
        ("parts not an array", r#"{"parts":{"root":{}}}"#.into()),
        (
            "part without name",
            r#"{"parts":[{"primitive":"Box"}]}"#.into(),
        ),
        (
            "part name not a string",
            r#"{"parts":[{"name":["root"]}]}"#.into(),
        ),
        ("part not an object", r#"{"parts":["root","title"]}"#.into()),
        (
            "duplicate parts key",
            r#"{"parts":[{"name":"root"},{"name":"title"}],"parts":[]}"#.into(),
        ),
        (
            "producer's serialisation-failure fallback",
            r#"{"error": "serialisation failed: x"}"#.into(),
        ),
        ("trailing garbage", format!("{real} x")),
        ("byte-order mark", format!("\u{feff}{real}")),
        (
            "deep nesting",
            format!("{}{}", "[".repeat(100_000), "]".repeat(100_000)),
        ),
    ]
}

#[test]
fn the_real_part_map_is_accepted_and_checks_are_live() {
    assert!(validate(&style(STYLE), Some(&part_map())).is_ok());
    assert!(unmatched_parts(&style(STYLE), Some(&part_map())).is_empty());
    // The oracle can fail: an unexported part is still caught.
    let wrong = style("style Card {\n  part footer {\n    color : \"red\" ;\n  }\n}\n");
    let errors = validate(&wrong, Some(&part_map())).unwrap_err();
    assert!(errors.iter().any(|e| e.kind == ErrorKind::UnknownPart));
    assert!(!malformed(&errors));
}

#[test]
fn every_malformed_part_map_is_refused_for_what_it_is() {
    for (why, document) in corpus() {
        for (shape, source) in [("two parts", STYLE), ("no parts", EMPTY_STYLE)] {
            let errors = validate(&style(source), Some(&document))
                .err()
                .unwrap_or_else(|| panic!("{why} / {shape}: accepted"));
            assert!(malformed(&errors), "{why} / {shape}: {errors:?}");
            // The refusal is the whole answer: no `UnknownPart` blaming a
            // stylesheet that is fine.
            assert_eq!(errors.len(), 1, "{why} / {shape}: {errors:?}");
        }
        // `unmatched_parts` has no error channel: a map it cannot read
        // matches nothing, so every part is reported, never none.
        let unmatched = unmatched_parts(&style(STYLE), Some(&document));
        assert_eq!(unmatched.len(), 2, "{why}: {unmatched:?}");
    }
}

/// Every strict prefix of the real part map is a truncated hand-off.
#[test]
fn every_truncation_of_the_real_part_map_is_refused() {
    let real = part_map();
    let def = style(EMPTY_STYLE);
    let mut checked = 0;
    for end in 0..real.len() {
        if !real.is_char_boundary(end) {
            continue;
        }
        let errors = validate(&def, Some(&real[..end]))
            .err()
            .unwrap_or_else(|| panic!("prefix of {end} bytes accepted: {:?}", &real[..end]));
        assert!(malformed(&errors), "prefix {end}: {errors:?}");
        checked += 1;
    }
    assert!(checked > 30, "only {checked} prefixes checked");
}

/// serde quotes an offending string; the diagnostic must stay one bounded
/// line even when that string is huge and holds a newline (CWE-117).
#[test]
fn the_diagnostic_is_bounded_and_one_line() {
    let hostile = format!("\"{}\\nforged: line\"", "A".repeat(10_000));
    let errors = validate(&style(EMPTY_STYLE), Some(&hostile)).unwrap_err();
    let message = &errors[0].message;
    assert!(message.len() < 400, "{} bytes", message.len());
    assert!(!message.contains('\n'), "{message}");
}

#[test]
fn no_part_map_still_skips_part_checks() {
    assert!(validate(&style(STYLE), None).is_ok());
    assert!(unmatched_parts(&style(STYLE), None).is_empty());
}
