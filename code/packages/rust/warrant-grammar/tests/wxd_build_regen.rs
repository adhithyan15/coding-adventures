//! WX-D1 `replicate`/`to_bytes`: the generated harness, checked in and
//! drift-tested. `tests/wxd_build_evidence.rs` compiles and runs it.

use std::collections::BTreeMap;

use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::codegen::DiagnosticCode;
use coding_adventures_warrant_grammar::evidence::{compile_rust_evidence_harness, EvidenceOptions};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// The driver's own panic-hook tolerance (CI-S16, issue #21974), reused rather
/// than copied. The generator still emits one process-global hook line; the
/// checked-in harness drops it, and the drift check ignores that line only.
#[allow(dead_code)]
#[path = "../examples/gen_evidence.rs"]
mod driver;

/// Are two harnesses equal once the hook line is stripped from both? A Windows
/// checkout may rewrite line endings, so those are normalised first.
fn same_harness(a: &str, b: &str) -> bool {
    let strip = |t: &str| driver::strip_panic_hook_lines(t.replace("\r\n", "\n").as_bytes());
    strip(a) == strip(b)
}

const SPEC: &str = include_str!("fixtures/wxd_build.warrant");
const GENERATED: &str = "tests/generated/wxd_build_evidence.rs";
const SPEC_PATH: &str = "code/packages/rust/warrant-grammar/tests/fixtures/wxd_build.warrant";

/// Generate the harness of `spec` with one bound operation, `fill`.
fn generate(spec: &str) -> Result<String, DiagnosticCode> {
    let doc = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &doc, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("the fixture must type-check");
    let bindings = format!(
        "package wxd_subject\nrevision 0\nspec {SPEC_PATH}\noutput code/packages/rust/warrant-grammar/{GENERATED}\nseed 1\nproperty_cases 16\nfuzz_iterations 16\nnegctl_fuzz_iterations 16\nexhaustive_budget 1000\nop fill export=fill faults=drop-last-result-byte\n"
    );
    let b = parse_evidence_bindings(&bindings).expect("bindings parse");
    let options = EvidenceOptions {
        package_crate: "wxd_subject".into(),
        spec_path: SPEC_PATH.into(),
        spec_sha256: "0".repeat(64),
        seed: 1,
        property_cases: 16,
        fuzz_iterations: 16,
        negctl_fuzz_iterations: 16,
        exhaustive_budget: 1000,
        arg_types: BTreeMap::new(),
        hosts: Default::default(),
    };
    compile_rust_evidence_harness(&file, &checked, &b, &options).map_err(|e| e.code)
}

#[test]
fn checked_in_builder_harness_matches_the_fixture_and_generator() {
    let text = generate(SPEC).expect("generation must succeed");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    if std::env::var("WARRANT_REGEN").is_ok() {
        let mut bytes = driver::strip_panic_hook_lines(text.as_bytes());
        // The helper ends every split piece with `\n`, the empty last one too.
        bytes.pop();
        std::fs::write(&path, bytes).expect("write generated harness");
        return;
    }
    let on_disk = std::fs::read_to_string(&path).expect("generated harness is checked in");
    assert!(
        same_harness(&on_disk, &text),
        "{GENERATED} is stale; rerun with WARRANT_REGEN=1"
    );
}

#[test]
fn the_tolerance_hides_no_other_difference() {
    // Negative control for `same_harness`: each edit below must be seen.
    let text = generate(SPEC).expect("generation must succeed");
    assert!(same_harness(&text, &text));
    for changed in [
        text.replacen("pub fn run_main", "pub fn run_mian", 1),
        text.replacen("pub fn run_main", "// extra\npub fn run_main", 1),
        text.replacen("return 2;", "return 3;", 1),
        text.replacen("            return 2;\n", "", 1),
        format!("{text}\n"),
    ] {
        assert_ne!(changed, text, "the edit must apply");
        assert!(!same_harness(&changed, &text));
        assert!(!same_harness(&text, &changed));
    }
}

#[test]
fn the_other_sequence_forms_are_still_refused_at_generation() {
    // Negative control for the gate in `wxd_checker`: a name outside its
    // generated list really is refused.
    for body in [
        "to_bytes(to_list(b\"41\")) == fill(n)",
        "len(range(to_int(n))) == len(fill(n))",
    ] {
        let spec = SPEC.replace("fill(n) == letters(to_int(n))", body);
        assert_ne!(spec, SPEC);
        assert_eq!(
            generate(&spec).unwrap_err(),
            DiagnosticCode::W0701,
            "{body}"
        );
    }
}

#[test]
fn only_a_document_that_builds_a_sequence_gets_the_builders() {
    let plain = "warrant t v1\n  op fill(n: U8) -> Bytes\n  labels fill:\n    n public\n  claim c:\n    forall n: U8. len(fill(n)) == to_nat(n)\n";
    let text = generate(plain).expect("generation must succeed");
    assert!(!text.contains("seq_replicate") && !text.contains("seq_to_bytes"));
}
