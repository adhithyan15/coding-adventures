//! VER04w section 9 / slice 2: the lane gate of the hardware profile.
//!
//! A document that says `profile hardware` is understood by exactly one lane:
//! the explicit `_hardware` entry points.  Every other public entry that takes a
//! document refuses it with `W0809`, and the refusal is the *default*: a forgotten
//! or future entry point refuses instead of accepting.  This file drives every
//! row of the VER04w 9.3 table that lives in this crate, with the one shared
//! fixture `lane-refusal.warrant` (VER04w 11), and checks the exact text of 9.2.
//!
//! ```text
//!   entry                                   lane id          result
//!   --------------------------------------  ---------------  ---------------
//!   parse_document                          rust-parse       W0809
//!   check_warrant / Checker::check          rust-check       W0809
//!   Evaluator::new(..).eval                 rust-eval        W0809
//!   compile_rust_l0_harness / to_tfv        rust-l0          W0809
//!   evidence generators and planner         rust-evidence    W0809
//!   corpus::generate_corpus                 corpus-v1        W0809
//!   parse_hardware_document / check_hardware / Evaluator::new_hardware   accept
//! ```

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, BindingManifest};
use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_warrant, check_warrant_with_limits, Checker, CheckerErrorKind,
    CheckerLimits, DiagnosticCode as CheckDiag,
};
use coding_adventures_warrant_grammar::codegen::{
    classify_claims, compile_rust_l0_harness, compile_warrant_to_tfv, extract_claim_cases,
    CodegenError, CodegenErrorKind, CodegenLimits, DiagnosticCode as GenDiag, EvalValue,
    Evaluator, RustL0Options,
};
use coding_adventures_warrant_grammar::corpus::generate_corpus;
use coding_adventures_warrant_grammar::evidence::state_roles::EvidenceSourceContext;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness, compile_rust_evidence_harness_with_source_context,
    compile_rust_evidence_harness_with_tables, generate_evidence_harness,
    generate_evidence_harness_with_tables, load_document_tables, plan_evidence_registrations,
    EvidenceOptions, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, refuse_in_lane, Declaration, Lane, LaneRefusal,
    ParserErrorKind, ParserLimits, Profile, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// The one fixture every lane test uses (VER04w 11).
const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant");

/// VER04w 9.2, word for word.
fn text(lane: &str) -> String {
    format!(
        "W0809 unsupported in this lane: this document uses the `hardware` profile, \
         which only the Rust lane implements (lane: {lane})"
    )
}

/// Parse `src` through the **hardware** entry (the only way to hold such a file).
fn with_hardware<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>, &SourceDocument<'_>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect("parse");
    assert_eq!(file.profile, Profile::Hardware);
    f(&file, &doc)
}

fn expect_codegen(err: CodegenError, lane: &str) {
    assert_eq!(err.code, GenDiag::W0809, "{err}");
    assert!(
        matches!(&err.kind, CodegenErrorKind::UnsupportedLane(l) if l.id() == lane),
        "{err:?}"
    );
    assert_eq!(err.to_string(), text(lane));
}

// ---- the entry points that accept ---------------------------------------------------------

#[test]
fn the_hardware_entries_accept_the_fixture() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let checked = check_hardware(file).expect("check_hardware accepts");
        assert_eq!(checked.module_name, "lane_refusal");
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        let Some(Declaration::Example(ex)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Example(_)))
        else {
            panic!("the fixture has an example");
        };
        let v = ev.eval(&ex.body, &HashMap::new()).expect("eval accepts");
        assert_eq!(v, EvalValue::Bool(true));
    });
}

#[test]
fn the_hardware_parse_entry_also_accepts_the_other_profiles() {
    // The explicit entry is a superset: it is the *ordinary* entries that refuse.
    for src in [
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n",
        "warrant m v1 profile algorithm\n  model f(a: Bool) -> Bool = a\n",
        "warrant m\n  error E = A\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let a = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        let b = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
        assert_eq!(a, b, "{src}");
    }
}

// ---- parser -------------------------------------------------------------------------------

#[test]
fn parse_document_refuses_a_hardware_document_with_the_exact_text() {
    let doc = SourceDocument::admit(LANE_REFUSAL.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("refused");
    assert_eq!(e.code(), "W0809");
    assert_eq!(e.kind(), ParserErrorKind::UnsupportedLane);
    assert_eq!(e.lane(), Some(Lane::RustParse));
    assert_eq!(e.to_string(), text("rust-parse"));
    // A refusal that is not W0809 carries no lane.
    let e = parse_document(&layout[..0], &doc, ParserLimits::default()).expect_err("empty");
    assert_eq!(e.lane(), None);
}

#[test]
fn the_gate_runs_on_the_header_so_a_broken_body_is_still_w0809() {
    // The refusal does not depend on the rest of the text being well formed, and no
    // work is spent on a body the lane will not read.
    let src = "warrant m v1 profile hardware\n  model Wide = Bits<17>\n  op f(\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("refused");
    assert_eq!(e.code(), "W0809");
}

// ---- checker ------------------------------------------------------------------------------

#[test]
fn check_warrant_refuses_a_hardware_file_obtained_any_other_way() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let e = check_warrant(file).expect_err("refused");
        assert_eq!(e.code, CheckDiag::W0809);
        assert!(matches!(e.kind, CheckerErrorKind::UnsupportedLane(Lane::RustCheck)));
        assert_eq!(e.to_string(), text("rust-check"));
        let e = check_warrant_with_limits(file, CheckerLimits::default()).expect_err("refused");
        assert_eq!(e.to_string(), text("rust-check"));
        let e = Checker::new(file, CheckerLimits::default()).check().expect_err("refused");
        assert_eq!(e.to_string(), text("rust-check"));
    });
}

#[test]
fn a_pure_file_whose_profile_field_is_edited_is_refused_too() {
    // `WarrantFile::profile` is a public field.  The gate reads it at each entry, so an
    // AST edited after parsing is refused as well as one parsed with the hardware entry.
    let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    check_warrant(&file).expect("pure checks");
    file.profile = Profile::Hardware;
    assert_eq!(check_warrant(&file).unwrap_err().to_string(), text("rust-check"));
    assert!(check_hardware(&file).is_ok());
}

// ---- evaluator ----------------------------------------------------------------------------

#[test]
fn an_evaluator_built_by_new_refuses_every_fallible_call_and_does_nothing_else() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let mut ev = Evaluator::new(file, CodegenLimits::default());
        let ex = file
            .declarations
            .iter()
            .find_map(|d| match d {
                Declaration::Example(e) => Some(e),
                _ => None,
            })
            .unwrap();
        for _ in 0..3 {
            let e = ev.eval(&ex.body, &HashMap::new()).expect_err("refused");
            expect_codegen(e, "rust-eval");
        }
        // The refusal is first: no work, no data, no depth was charged.
        assert_eq!(ev.work_used(), 0);
        assert_eq!(ev.data_used(), 0);
        ev.reset_work();
        assert_eq!(ev.work_used(), 0);
    });
}

// ---- generators ---------------------------------------------------------------------------

const BINDINGS: &str = "package gate\nrevision r1\nspec lane-refusal.warrant\noutput out.rs\n\
                        seed 1\nproperty_cases 1\nfuzz_iterations 1\nnegctl_fuzz_iterations 1\n";

fn options(spec: &str) -> EvidenceOptions {
    let b = parse_evidence_bindings(BINDINGS).expect("bindings");
    EvidenceOptions {
        package_crate: b.manifest.package.clone(),
        spec_path: b.spec.clone(),
        spec_sha256: "0".repeat(64),
        seed: b.seed,
        property_cases: b.property_cases,
        fuzz_iterations: b.fuzz_iterations,
        negctl_fuzz_iterations: b.negctl_fuzz_iterations,
        exhaustive_budget: b.exhaustive_budget,
        arg_types: b.arg_types.clone(),
        hosts: Default::default(),
    }
    .tap(|o| assert_eq!(o.spec_path, spec))
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&Self)) -> Self {
        f(&self);
        self
    }
}
impl<T> Tap for T {}

#[test]
fn the_l0_generators_refuse_with_the_l0_lane() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let checked = check_hardware(file).unwrap();
        let manifest = BindingManifest {
            package: "gate".into(),
            revision: "r1".into(),
            bindings: BTreeMap::new(),
        };
        let l0 = RustL0Options {
            package_crate: "gate".into(),
            spec_path: "lane-refusal.warrant".into(),
        };
        expect_codegen(
            compile_warrant_to_tfv(file, CodegenLimits::default()).unwrap_err(),
            "rust-l0",
        );
        expect_codegen(
            compile_rust_l0_harness(file, &checked, &manifest, &l0).unwrap_err(),
            "rust-l0",
        );
    });
}

#[test]
fn the_evidence_generators_and_planner_refuse_with_the_evidence_lane() {
    with_hardware(LANE_REFUSAL, |file, doc| {
        let checked = check_hardware(file).unwrap();
        let bindings = parse_evidence_bindings(BINDINGS).unwrap();
        let opts = options("lane-refusal.warrant");
        let ctx = EvidenceSourceContext {
            warrant: doc,
            bindings: BINDINGS.as_bytes(),
        };
        expect_codegen(
            compile_rust_evidence_harness(file, &checked, &bindings, &opts).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            compile_rust_evidence_harness_with_tables(
                file,
                &checked,
                &bindings,
                &opts,
                &TableSet::NONE,
            )
            .unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            compile_rust_evidence_harness_with_source_context(
                file,
                &checked,
                &bindings,
                &opts,
                &TableSet::NONE,
                ctx,
            )
            .unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            generate_evidence_harness(file, &bindings.manifest, &opts).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            generate_evidence_harness_with_tables(
                file,
                &bindings.manifest,
                &opts,
                &TableSet::NONE,
            )
            .unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            plan_evidence_registrations(file, &checked, &bindings, &opts, ctx).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            load_document_tables(file, Path::new(".")).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(classify_claims(file).unwrap_err(), "rust-evidence");
        expect_codegen(extract_claim_cases(file).unwrap_err(), "rust-evidence");
        let e = coding_adventures_warrant_grammar::driver::validate_driver_consistency(
            file, &bindings,
        )
        .unwrap_err();
        assert_eq!(e.code, CheckDiag::W0809);
        assert_eq!(e.to_string(), text("rust-evidence"));
    });
}

#[test]
fn the_v1_corpus_compiler_refuses_with_the_corpus_v1_lane() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let e = generate_corpus(file, LANE_REFUSAL.as_bytes()).unwrap_err();
        assert_eq!(e.to_string(), text("corpus-v1"));
    });
}

// ---- refuse_in_lane -----------------------------------------------------------------------

#[test]
fn refuse_in_lane_names_every_lane_of_the_registry() {
    let ids: Vec<&str> = Lane::ALL.iter().map(|l| l.id()).collect();
    assert_eq!(
        ids,
        [
            "rust-parse",
            "rust-check",
            "rust-eval",
            "rust-l0",
            "rust-evidence",
            "corpus-v1",
            "corpus-v2",
            "realizes-binding"
        ]
    );
    with_hardware(LANE_REFUSAL, |file, _| {
        for lane in Lane::ALL {
            let r: LaneRefusal = refuse_in_lane(file, lane).expect_err("refused");
            assert_eq!(r.lane, lane);
            assert_eq!(r.code(), "W0809");
            assert_eq!(r.to_string(), text(lane.id()));
            assert_eq!(format!("{lane}"), lane.id());
        }
    });
}

#[test]
fn refuse_in_lane_lets_the_other_profiles_through() {
    for src in [
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n",
        "warrant m v1 profile algorithm\n  model f(a: Bool) -> Bool = a\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        for lane in Lane::ALL {
            assert!(refuse_in_lane(&file, lane).is_ok());
        }
    }
}

// ---- the ordinary entries are unchanged for every other profile ---------------------------

#[test]
fn pure_and_algorithm_documents_still_pass_every_ordinary_entry() {
    for src in [
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n  example e: f(true) == true\n",
        "warrant m v1 profile algorithm\n  model f(a: Bool) -> Bool = a\n  example e: f(true) == true\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        check_warrant(&file).expect("checks");
        let mut ev = Evaluator::new(&file, CodegenLimits::default());
        let Some(Declaration::Example(ex)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Example(_)))
        else {
            panic!("example")
        };
        assert_eq!(ev.eval(&ex.body, &HashMap::new()).unwrap(), EvalValue::Bool(true));
        assert!(compile_warrant_to_tfv(&file, CodegenLimits::default()).is_ok());
    }
}
