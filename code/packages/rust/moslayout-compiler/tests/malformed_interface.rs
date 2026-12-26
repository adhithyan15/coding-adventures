//! The interface descriptor hand-off fails closed (#22282).
//!
//! `validate(def, Some(json))` checks a layout against the component's
//! interface, which mosmodel hands over as JSON text. It used to read that
//! text leniently. An unparseable document, a missing `slots` array, or a
//! slot without a name all became "no such slot", and validation went on
//! against an empty or partial set. The effect was never a clean bypass,
//! but always a wrong answer:
//!
//! | layout uses…            | lenient result                          |
//! |-------------------------|-----------------------------------------|
//! | a slot                  | `UnknownSlot`: blames the layout        |
//! | no slots or emits       | `Ok`: a vacuous pass                     |
//! | a nameless slot entry   | that slot silently dropped              |
//! | a duplicated `slots` key| the last copy silently wins (CWE-436)   |
//!
//! Now any document that is not a well-formed mosmodel descriptor is
//! refused with `MalformedInterface` before anything is checked against it.
//! Weaknesses covered:
//! - CWE-20 / CWE-1286: improper (syntactic) input validation;
//! - CWE-636: not failing securely;
//! - CWE-436: interpretation conflict (duplicate keys);
//! - CWE-674: deep nesting must not overflow the stack.
//!
//! `None` still means "no interface, skip these checks". That is a
//! deliberate caller choice, not a corrupted hand-off.

use moslayout_compiler::{parse_layout, validate, CompileError, ErrorKind, LayoutDef};

const INTERFACE: &str = "component Greeting {\n  slot title : text ;\n  emit clicked ;\n}\n";

/// A layout that reads the `title` slot: validation has something to check.
const USES_SLOT: &str = "layout Greeting {\n  Text ( content: slot: title )\n}\n";

/// A layout that reads nothing from the interface: the vacuous-pass case.
const USES_NOTHING: &str = "layout Greeting {\n  Text ( content: \"hi\" )\n}\n";

fn descriptor() -> String {
    mosmodel_compiler::compile(INTERFACE)
        .expect("the interface compiles")
        .descriptor_json
}

fn layout(source: &str) -> LayoutDef {
    // `compile` without an interface parses and lowers; `validate` is then
    // called by the test with the document under attack.
    moslayout_compiler::compile(source, None)
        .unwrap_or_else(|e| panic!("layout compiles: {e:?}"))
        .def
}

fn malformed(errors: &[CompileError]) -> bool {
    errors
        .iter()
        .any(|e| e.kind == ErrorKind::MalformedInterface)
}

/// Documents that are not a mosmodel descriptor, each with the defect it has.
fn corpus() -> Vec<(&'static str, String)> {
    let real = descriptor();
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    vec![
        ("empty", String::new()),
        ("whitespace", " \n\t".into()),
        ("not JSON", "slots: title".into()),
        ("null", "null".into()),
        ("array", "[]".into()),
        ("number", "42".into()),
        ("string", "\"descriptor\"".into()),
        ("empty object", "{}".into()),
        ("no emits", r#"{"component":"Greeting","slots":[]}"#.into()),
        ("no slots", r#"{"component":"Greeting","emits":[]}"#.into()),
        ("slots not an array", r#"{"slots":{},"emits":[]}"#.into()),
        (
            "emits not an array",
            r#"{"slots":[],"emits":"clicked"}"#.into(),
        ),
        (
            "slot without name",
            r#"{"slots":[{"type":"text","required":true}],"emits":[]}"#.into(),
        ),
        (
            "slot without type",
            r#"{"slots":[{"name":"title"}],"emits":[]}"#.into(),
        ),
        (
            "slot name not a string",
            r#"{"slots":[{"name":5}],"emits":[]}"#.into(),
        ),
        (
            "slot not an object",
            r#"{"slots":["title"],"emits":[]}"#.into(),
        ),
        ("emit without name", r#"{"slots":[],"emits":[{}]}"#.into()),
        (
            "duplicate slots key",
            r#"{"slots":[{"name":"title"}],"slots":[],"emits":[]}"#.into(),
        ),
        (
            "producer's serialisation-failure fallback",
            r#"{"error": "serialisation failed: x"}"#.into(),
        ),
        ("trailing garbage", format!("{real} x")),
        ("byte-order mark", format!("\u{feff}{real}")),
        ("deep nesting", deep),
    ]
}

#[test]
fn the_real_descriptor_is_accepted_and_checks_are_live() {
    // Positive control: the real hand-off validates the slot it declares…
    assert!(validate(&layout(USES_SLOT), Some(&descriptor())).is_ok());
    // …and still catches a slot it does not, so the oracle can fail.
    let wrong = layout("layout Greeting {\n  Text ( content: slot: subtitle )\n}\n");
    let errors = validate(&wrong, Some(&descriptor())).unwrap_err();
    assert!(errors.iter().any(|e| e.kind == ErrorKind::UnknownSlot));
    assert!(!malformed(&errors));
}

#[test]
fn every_malformed_descriptor_is_refused_for_what_it_is() {
    for (why, document) in corpus() {
        for (shape, source) in [("uses a slot", USES_SLOT), ("uses nothing", USES_NOTHING)] {
            let errors = validate(&layout(source), Some(&document))
                .err()
                .unwrap_or_else(|| panic!("{why} / {shape}: accepted"));
            assert!(malformed(&errors), "{why} / {shape}: {errors:?}");
            // The refusal is the whole answer: no `UnknownSlot` blaming a
            // layout that is fine.
            assert_eq!(errors.len(), 1, "{why} / {shape}: {errors:?}");
        }
    }
}

/// Every strict prefix of the real descriptor is a truncated hand-off.
/// None of them may be read as a smaller interface.
#[test]
fn every_truncation_of_the_real_descriptor_is_refused() {
    let real = descriptor();
    let def = layout(USES_NOTHING);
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
    assert!(checked > 50, "only {checked} prefixes checked");
}

/// serde quotes an offending string in its message. The diagnostic must
/// stay one bounded line even when that string is huge and holds a newline
/// (CWE-117), and a long truncated document must not be echoed whole.
#[test]
fn the_diagnostic_is_bounded_and_one_line() {
    let truncated = format!("{{\"slots\": [{}", "\"x\",".repeat(50_000));
    let quoted = format!("\"{}\\nforged: line\"", "A".repeat(10_000));
    let wrong_name = format!(
        "{{\"slots\":[{{\"name\":{{\"{}\\nforged\":1}}}}],\"emits\":[]}}",
        "B".repeat(10_000)
    );
    for document in [truncated, quoted, wrong_name] {
        let errors = validate(&layout(USES_NOTHING), Some(&document)).unwrap_err();
        let message = &errors[0].message;
        assert!(message.len() < 400, "{} bytes: {message}", message.len());
        assert!(!message.contains('\n'), "{message}");
    }
}

#[test]
fn no_interface_still_skips_interface_checks() {
    // `None` is the caller saying "no interface": a slot reference cannot
    // be checked and is not an error. Unchanged by #22282.
    assert!(validate(&layout(USES_SLOT), None).is_ok());
}

#[test]
fn parse_layout_is_unaffected() {
    assert!(parse_layout(USES_SLOT).is_ok());
}
